// Portable JSON array: a versioned header followed by one object per reminder.
// Export runs in a read transaction. Preview streams into a temporary database.
use crate::store::{error, now, Result, Store};
use chrono::Datelike;
use rusqlite::{params, Connection, Row, TransactionBehavior};
use serde::de::{Error as _, SeqAccess, Visitor};
use serde::ser::{SerializeSeq, Serializer as _};
use serde::{Deserialize, Deserializer as _, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use tempfile::{NamedTempFile, TempDir};

const FORMAT: &str = "mytip-backup";
const COLUMNS: &str =
    "id,title,due,done,notified,notification_failed,created,updated,repeat_days,series_id,nominal,hourly,month_day,centered,manual,slot";
const INSERT: &str = "INSERT INTO reminders(id,title,due,done,notified,notification_failed,created,updated,repeat_days,series_id,nominal,hourly,month_day,centered,manual,slot)
                      VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    format: String,
    version: u32,
    exported_at: i64,
    count: u64,
    preferences: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    id: String,
    title: String,
    due: i64,
    #[serde(deserialize_with = "Option::deserialize")]
    done: Option<i64>,
    #[serde(deserialize_with = "Option::deserialize")]
    notified: Option<i64>,
    notification_failed: bool,
    created: i64,
    updated: i64,
    repeat_days: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hourly: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    month_day: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    centered: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    manual: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    series_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    nominal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
}

impl Record {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            title: r.get(1)?,
            due: r.get(2)?,
            done: r.get(3)?,
            notified: r.get(4)?,
            notification_failed: r.get(5)?,
            created: r.get(6)?,
            updated: r.get(7)?,
            repeat_days: r.get(8)?,
            series_id: r.get(9)?,
            nominal: r.get(10)?,
            hourly: r.get(11)?,
            month_day: r.get(12)?,
            centered: r.get(13)?,
            manual: r.get(14)?,
            slot: r.get(15)?,
        })
    }
    fn validate(&self) -> Result<()> {
        if self.id.is_empty()
            || !(1..=120).contains(&self.title.trim().chars().count())
            || !(0..=8_640_000_000_000_000).contains(&self.due)
            || !matches!(self.repeat_days, 0 | 1 | 7)
            || self.series_id.as_deref() == Some("")
            || (self.hourly && self.repeat_days != 0)
            || self
                .month_day
                .is_some_and(|day| !(1..=31).contains(&day) || self.hourly || self.repeat_days != 0)
            || (self.repeat_days == 0 && !self.hourly && self.month_day.is_none())
                != self.series_id.is_none()
        {
            return Err("备份中有无效的提醒".into());
        }
        if let Some(time) = self.nominal.as_ref().or(self.slot.as_ref()) {
            let planned: chrono::NaiveDateTime =
                time.parse().map_err(|_| "重复提醒的计划时间无效")?;
            let head = self.nominal.is_some();
            if self.series_id.is_none()
                || (head && (self.done.is_some() || self.notified.is_some() || self.slot.is_some()))
            {
                return Err("重复提醒的计划时间或状态无效".into());
            }
            if self
                .month_day
                .is_some_and(|day| planned.day() != day.min(u32::from(planned.num_days_in_month())))
            {
                return Err("每月提醒的计划日期无效".into());
            }
            if self.hourly && head {
                if planned != crate::recurrence::utc(self.due)? {
                    return Err("每小时提醒的计划时间无效".into());
                }
            } else {
                crate::recurrence::civil(self.due)?;
            }
        }
        Ok(())
    }
    fn insert(&self, stmt: &mut rusqlite::Statement<'_>) -> Result<()> {
        stmt.execute(params![
            self.id,
            self.title,
            self.due,
            self.done,
            self.notified,
            self.notification_failed,
            self.created,
            self.updated,
            self.repeat_days,
            self.series_id,
            self.nominal,
            self.hourly,
            self.month_day,
            self.centered,
            self.manual,
            self.slot
        ])
        .map_err(error)?;
        Ok(())
    }
}

fn preferences(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare("SELECT key,value FROM preferences WHERE key != 'welcomePending'")
        .map_err(error)?;
    let values = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(error)?;
    Ok(values)
}

fn records(conn: &Connection, mut visit: impl FnMut(Record) -> Result<()>) -> Result<()> {
    // Preserve occurrence generation order when restoring one-off edits and snoozes.
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM reminders ORDER BY rowid"))
        .map_err(error)?;
    let mut rows = stmt.query([]).map_err(error)?;
    while let Some(row) = rows.next().map_err(error)? {
        visit(Record::read(row).map_err(error)?)?;
    }
    Ok(())
}

fn snapshot(conn: &Connection, file: &mut File) -> Result<()> {
    let header = Header {
        format: FORMAT.into(),
        version: 1,
        exported_at: now(),
        count: conn
            .query_row("SELECT count(*) FROM reminders", [], |r| r.get(0))
            .map_err(error)?,
        preferences: preferences(conn)?,
    };
    let mut writer = BufWriter::new(file);
    let mut encoder = serde_json::Serializer::new(&mut writer);
    let mut seq = encoder.serialize_seq(None).map_err(error)?;
    seq.serialize_element(&header).map_err(error)?;
    records(conn, |record| seq.serialize_element(&record).map_err(error))?;
    seq.end().map_err(error)?;
    writer.flush().map_err(error)?;
    writer.get_ref().sync_all().map_err(error)
}

pub fn export(database: &Path, destination: &Path) -> Result<()> {
    if !destination
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        return Err("请选择以 .json 结尾的文件名".into());
    }
    let mut reader =
        Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(error)?;
    let tx = reader.transaction().map_err(error)?;
    let mut tmp =
        NamedTempFile::new_in(destination.parent().ok_or("保存位置无效")?).map_err(error)?;
    snapshot(&tx, tmp.as_file_mut())?;
    tx.commit().map_err(error)?;
    tmp.persist(destination).map_err(error)?;
    Ok(())
}

struct ImportRows<'a>(&'a Connection);
impl<'de> Visitor<'de> for ImportRows<'_> {
    type Value = Header;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("桌角日历 JSON 备份")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> std::result::Result<Header, A::Error> {
        let header: Header = input
            .next_element()?
            .ok_or_else(|| A::Error::custom("缺少备份信息"))?;
        if header.format != FORMAT || header.version != 1 {
            return Err(A::Error::custom("文件格式或备份版本不受支持"));
        }
        if !(0..=253_402_300_799_999).contains(&header.exported_at) {
            return Err(A::Error::custom("备份时间无效"));
        }
        for (key, value) in &header.preferences {
            let valid = match key.as_str() {
                "anchor" => serde_json::from_str::<(i32, i32)>(value).is_ok(),
                "transparency" => value.parse::<u8>().is_ok_and(|n| n <= 100),
                "cardRows" => matches!(value.as_str(), "1" | "2" | "3"),
                "showLunar" | "pinned" | "defaultCentered" | "defaultManual" => {
                    matches!(value.as_str(), "true" | "false")
                }
                _ => false,
            };
            if !valid {
                return Err(A::Error::custom("窗口设置无效或版本过新"));
            }
            self.0
                .execute("INSERT INTO preferences VALUES(?1,?2)", params![key, value])
                .map_err(A::Error::custom)?;
        }
        let mut stmt = self.0.prepare(INSERT).map_err(A::Error::custom)?;
        let mut count = 0u64;
        while let Some(record) = input.next_element::<Record>()? {
            record.validate().map_err(A::Error::custom)?;
            record.insert(&mut stmt).map_err(A::Error::custom)?;
            count += 1;
        }
        if count != header.count {
            return Err(A::Error::custom("备份条数不符"));
        }
        Ok(header)
    }
}

pub struct Preview {
    staged: Store,
    _directory: TempDir,
    pub exported_at: i64,
    pub pending: u64,
    pub completed: u64,
    pub series: u64,
}

pub fn preview(path: &Path) -> Result<Preview> {
    let file = File::open(path).map_err(error)?;
    let directory = tempfile::tempdir().map_err(error)?;
    let mut staged = Store::open(&directory.path().join("preview.sqlite3"))?;
    let tx = staged.0.transaction().map_err(error)?;
    // Older backups may omit settings that used the old installation defaults.
    tx.execute("DELETE FROM preferences", []).map_err(error)?;
    let mut decoder = serde_json::Deserializer::from_reader(BufReader::new(file));
    let header = decoder.deserialize_seq(ImportRows(&tx)).map_err(error)?;
    decoder.end().map_err(error)?;
    let invalid: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM reminders WHERE series_id IS NOT NULL
        GROUP BY series_id HAVING count(nominal) != 1 OR min(repeat_days) != max(repeat_days) OR min(hourly) != max(hourly) OR min(coalesce(month_day,0)) != max(coalesce(month_day,0)))",
            [],
            |r| r.get(0),
        )
        .map_err(error)?;
    if invalid {
        return Err("重复提醒缺少下一次计划或周期不一致".into());
    }
    let (completed, series): (u64, u64) = tx
        .query_row(
            "SELECT count(done),count(nominal) FROM reminders",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(error)?;
    tx.commit().map_err(error)?;
    Ok(Preview {
        staged,
        _directory: directory,
        exported_at: header.exported_at,
        pending: header.count - completed,
        completed,
        series,
    })
}

impl Preview {
    pub fn restore(mut self, target: &mut Store, recovery_dir: &Path) -> Result<PathBuf> {
        // Treat elapsed deadlines as missed on startup. Existing notification markers survive.
        self.staged.rebase_series()?;
        self.staged.recover_due(now())?;
        let tx = target
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        fs::create_dir_all(recovery_dir).map_err(error)?;
        let mut auto = tempfile::Builder::new()
            .prefix("恢复前-")
            .suffix(".json")
            .tempfile_in(recovery_dir)
            .map_err(error)?;
        snapshot(&tx, auto.as_file_mut())?;
        let (_, recovery) = auto.keep().map_err(error)?;
        tx.execute("DELETE FROM reminders", []).map_err(error)?;
        tx.execute("DELETE FROM preferences", []).map_err(error)?;
        {
            let mut stmt = tx.prepare(INSERT).map_err(error)?;
            records(&self.staged.0, |record| record.insert(&mut stmt))?;
        }
        for (k, v) in preferences(&self.staged.0)? {
            tx.execute("INSERT INTO preferences VALUES(?1,?2)", params![k, v])
                .map_err(error)?;
        }
        tx.commit().map_err(error)?;
        Ok(recovery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn json(path: &Path) -> Vec<Value> {
        serde_json::from_reader(File::open(path).unwrap()).unwrap()
    }

    #[test]
    fn transfer_between_computers_preserves_history_and_can_be_undone() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let source = Store::open(&a.path().join("calendar.sqlite3")).unwrap();
        source
            .0
            .execute_batch(
                "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10000)
            INSERT INTO reminders(id,title,due,done,notified,notification_failed,created,updated)
            SELECT 'old-'||i,'历史记录',i,i+2,i+1,0,0,i+2 FROM n;
            INSERT INTO reminders(id,title,due,notified,notification_failed,created,updated)
            VALUES('late','逾期',10,12,1,1,12);",
            )
            .unwrap();
        let mut source = source;
        let at = now();
        source
            .change(
                crate::store::Change::Create {
                    id: "weekly".into(),
                    title: "周报".into(),
                    due: at + 86400000,
                    repeat_days: 7,
                    hourly: false,
                    monthly: false,
                    centered: Some(false),
                    manual: Some(false),
                },
                at,
            )
            .unwrap();
        source
            .change(
                crate::store::Change::Snooze {
                    id: "weekly".into(),
                },
                at,
            )
            .unwrap();
        source.set_pref("anchor", "[20,30]").unwrap();
        source.set_pref("pinned", "true").unwrap();
        source.set_pref("transparency", "65").unwrap();
        source.set_pref("cardRows", "3").unwrap();
        source.set_pref("showLunar", "false").unwrap();
        source.set_pref("defaultCentered", "false").unwrap();
        source.set_pref("defaultManual", "false").unwrap();
        let file = a.path().join("桌角日历.json");
        export(&a.path().join("calendar.sqlite3"), &file).unwrap();
        let copied = b.path().join("备份.json");
        fs::copy(&file, &copied).unwrap();
        let original = json(&copied);
        let db = b.path().join("calendar.sqlite3");
        let mut dest = Store::open(&db).unwrap();
        assert_eq!(dest.pref("pinned").unwrap().as_deref(), Some("true"));
        assert_eq!(dest.pref("transparency").unwrap().as_deref(), Some("20"));
        // Simulate an older installation that never customized its defaults.
        dest.0.execute("DELETE FROM preferences", []).unwrap();
        dest.change(
            crate::store::Change::Create {
                id: "only-b".into(),
                title: "原来的事项".into(),
                due: at + 600000,
                repeat_days: 0,
                hourly: false,
                monthly: false,
                centered: Some(false),
                manual: Some(false),
            },
            at,
        )
        .unwrap();
        let recovery_dir = b.path().join("backups");
        let plan = preview(&copied).unwrap();
        assert_eq!((plan.pending, plan.completed, plan.series), (3, 10000, 1));
        let recovery = plan.restore(&mut dest, &recovery_dir).unwrap();
        preview(&copied)
            .unwrap()
            .restore(&mut dest, &recovery_dir)
            .unwrap();
        export(&db, &copied).unwrap();
        let roundtrip = json(&copied);
        assert_eq!(original[0]["preferences"], roundtrip[0]["preferences"]);
        assert_eq!(original[1..], roundtrip[1..]);
        preview(&recovery)
            .unwrap()
            .restore(&mut dest, &recovery_dir)
            .unwrap();
        assert_eq!(
            dest.0
                .query_row("SELECT id FROM reminders", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "only-b"
        );
        assert_eq!(dest.pref("pinned").unwrap(), None);
        assert_eq!(dest.pref("transparency").unwrap(), None);
        let mut invalid = original;
        invalid[0]["preferences"]["transparency"] = "101".into();
        fs::write(&copied, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(preview(&copied).is_err());
    }

    #[test]
    fn hourly_backup_restores_next_occurrence_and_rejects_invalid_schedule() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("source.sqlite3");
        let mut source = Store::open(&path).unwrap();
        let at = now();
        let due = at + 3_600_000;
        source
            .change(
                crate::store::Change::Create {
                    id: "hourly".into(),
                    title: "活动一下".into(),
                    due,
                    repeat_days: 0,
                    hourly: true,
                    monthly: false,
                    centered: Some(false),
                    manual: Some(false),
                },
                at,
            )
            .unwrap();
        source
            .change(
                crate::store::Change::Complete {
                    id: "hourly".into(),
                },
                at,
            )
            .unwrap();
        let file = d.path().join("backup.json");
        export(&path, &file).unwrap();
        let plan = preview(&file).unwrap();
        assert_eq!((plan.pending, plan.completed, plan.series), (1, 1, 1));
        let mut dest = Store::open(&d.path().join("dest.sqlite3")).unwrap();
        plan.restore(&mut dest, &d.path().join("backups")).unwrap();
        assert_eq!(dest.next_alarm().unwrap(), Some(due + 3_600_000));
        assert_eq!(
            dest.take_due(due + 3_600_000).unwrap().system,
            Some("活动一下 · 每小时".into())
        );
        assert_eq!(dest.next_alarm().unwrap(), Some(due + 7_200_000));
        let mut rows = json(&file);
        let head = rows.iter_mut().find(|r| r["nominal"].is_string()).unwrap();
        head["due"] = (due + 5).into();
        fs::write(&file, serde_json::to_vec(&rows).unwrap()).unwrap();
        assert!(preview(&file).is_err());
    }

    #[test]
    fn monthly_backup_in_february_restores_the_original_day_in_march() {
        use crate::{recurrence::resolve, store::Change};
        let local = |s: &str| resolve(s.parse().unwrap()).unwrap();
        let at = local("2099-01-30T10:05:00");
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("source.sqlite3");
        let mut source = Store::open(&path).unwrap();
        source
            .change(
                Change::Create {
                    id: "bill".into(),
                    title: "月账单".into(),
                    due: local("2099-01-31T10:05:00"),
                    repeat_days: 0,
                    hourly: false,
                    monthly: true,
                    centered: Some(true),
                    manual: Some(true),
                },
                at,
            )
            .unwrap();
        source
            .change(Change::Complete { id: "bill".into() }, at)
            .unwrap();
        let file = d.path().join("monthly.json");
        export(&path, &file).unwrap();
        let mut dest = Store::open(&d.path().join("dest.sqlite3")).unwrap();
        preview(&file)
            .unwrap()
            .restore(&mut dest, &d.path().join("backups"))
            .unwrap();
        let february = local("2099-02-28T10:05:00");
        assert_eq!(dest.next_alarm().unwrap(), Some(february));
        let alert = dest.take_due(february).unwrap().center.unwrap();
        assert_eq!(alert.count, 1);
        assert!(alert.manual);
        assert_eq!(
            dest.next_alarm().unwrap(),
            Some(local("2099-03-31T10:05:00"))
        );
        let mut rows = json(&file);
        let head = rows
            .iter_mut()
            .find(|row| row["nominal"].is_string())
            .unwrap();
        head["monthDay"] = 30.into();
        fs::write(&file, serde_json::to_vec(&rows).unwrap()).unwrap();
        assert!(preview(&file).is_err());
    }

    #[test]
    fn malformed_backup_is_rejected_and_failed_restore_rolls_back() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("live.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .0
            .execute_batch(
                "INSERT INTO reminders(id,title,due,created,updated) VALUES('a','原数据',42,0,0)",
            )
            .unwrap();
        let source = d.path().join("in.json");
        export(&path, &source).unwrap();
        let data = json(&source);
        for mutation in [
            "version",
            "duplicate",
            "count",
            "missing",
            "series",
            "truncated",
        ] {
            let mut rows = data.clone();
            match mutation {
                "version" => rows[0]["version"] = 2.into(),
                "duplicate" => {
                    rows.push(rows[1].clone());
                    rows[0]["count"] = 2.into();
                }
                "count" => rows[0]["count"] = 99.into(),
                "missing" => {
                    rows[1].as_object_mut().unwrap().remove("notified");
                }
                "series" => {
                    rows[1]["seriesId"] = "s".into();
                    rows[1]["repeatDays"] = 1.into();
                }
                _ => (),
            }
            let mut bytes = serde_json::to_vec(&rows).unwrap();
            if mutation == "truncated" {
                bytes.pop();
            }
            fs::write(&source, bytes).unwrap();
            assert!(preview(&source).is_err(), "{mutation}");
        }
        export(&path, &source).unwrap();
        let staged = preview(&source).unwrap();
        fs::write(&source, b"changed after preview").unwrap();
        // A failure after deleting the target rows must still roll back.
        store.0.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON reminders BEGIN SELECT RAISE(ABORT,'test rollback'); END;").unwrap();
        assert!(staged
            .restore(&mut store, &d.path().join("backups"))
            .is_err());
        assert_eq!(
            store
                .0
                .query_row("SELECT notified FROM reminders WHERE id='a'", [], |r| {
                    r.get::<_, Option<i64>>(0)
                })
                .unwrap(),
            None
        );
        export(&path, &source).unwrap();
        assert!(preview(&source)
            .unwrap()
            .restore(&mut store, &source)
            .is_err());
        assert_eq!(
            serde_json::to_value(store.summary(now(), [0, 0]).unwrap()).unwrap()["overdue"],
            1
        );
    }

    #[test]
    fn restoring_missed_recurring_deadline_keeps_overdue_and_arms_one_future_alarm() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("calendar.sqlite3");
        let mut s = Store::open(&db).unwrap();
        let past = now() - 5 * 86400000;
        s.change(
            crate::store::Change::Create {
                id: "daily".into(),
                title: "签到".into(),
                due: past,
                repeat_days: 1,
                hourly: false,
                monthly: false,
                centered: Some(false),
                manual: Some(false),
            },
            past - 1,
        )
        .unwrap();
        let f = d.path().join("old.json");
        export(&db, &f).unwrap();
        for _ in 0..2 {
            preview(&f)
                .unwrap()
                .restore(&mut s, &d.path().join("backups"))
                .unwrap();
            assert!(s.take_due(now()).unwrap().system.is_none());
            assert_eq!(
                serde_json::to_value(s.summary(now(), [0, 0]).unwrap()).unwrap()["overdue"],
                1
            );
            assert!(s.next_alarm().unwrap().unwrap() > now());
            assert_eq!(
                s.0.query_row("SELECT count(*) FROM reminders", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                2
            );
        }
    }
}
