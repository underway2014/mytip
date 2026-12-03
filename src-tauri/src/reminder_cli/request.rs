use crate::store::{error, now, Change, Reminder, Result, Store};
use crate::updates::UpdatePolicy;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Default, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Repeat {
    #[default]
    Once,
    Hourly,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Add {
    request_id: Uuid,
    title: String,
    at: String,
    #[serde(default)]
    repeat: Repeat,
}

impl Add {
    fn action(&self) -> Result<(Change, String)> {
        let due = parse_time(&self.at)?;
        let title = self.title.trim();
        if due <= now() || !(1..=120).contains(&title.chars().count()) {
            return Err("请输入 1–120 字的提醒内容，并选择未来的时间".into());
        }
        let action = Change::Create {
            id: self.request_id.to_string(),
            title: title.into(),
            due,
            repeat_days: match self.repeat {
                Repeat::Daily => 1,
                Repeat::Weekly => 7,
                _ => 0,
            },
            hourly: matches!(self.repeat, Repeat::Hourly),
            monthly: matches!(self.repeat, Repeat::Monthly),
            centered: None,
            manual: None,
        };
        Ok((action, local_time(due)?))
    }
}

fn parse_time(value: &str) -> Result<i64> {
    DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.timestamp_millis())
        .map_err(|_| "时间需要使用带时区的 RFC 3339 格式".into())
}

fn local_time(due: i64) -> Result<String> {
    Ok(DateTime::from_timestamp_millis(due)
        .ok_or("时间超出范围")?
        .with_timezone(&Local)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, false))
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Scope {
    #[default]
    Occurrence,
    Series,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Expected {
    title: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Request {
    Add(Add),
    Find {
        title: String,
        at: Option<String>,
    },
    Edit {
        id: String,
        title: Option<String>,
        at: Option<String>,
        #[serde(default)]
        scope: Scope,
        expected: Option<Expected>,
    },
    Delete {
        id: String,
        #[serde(default)]
        scope: Scope,
        expected: Option<Expected>,
    },
}

fn period(item: &Reminder) -> Repeat {
    if item.hourly {
        Repeat::Hourly
    } else if item.month_day.is_some() {
        Repeat::Monthly
    } else {
        match item.repeat_days {
            1 => Repeat::Daily,
            7 => Repeat::Weekly,
            _ => Repeat::Once,
        }
    }
}

fn target(db: &Store, id: &str, expected: Option<&Expected>, scope: Scope) -> Result<Reminder> {
    let item = db.reminder_by_id(id)?.ok_or("找不到该提醒，请核对编号")?;
    if item.done.is_some() {
        return Err("该提醒已经完成".into());
    }
    if let Some(snapshot) = expected {
        if item.title != snapshot.title || item.due != parse_time(&snapshot.at)? {
            return Err("提醒已改变，请重新查找后核对".into());
        }
    }
    if scope == Scope::Series && matches!(period(&item), Repeat::Once) {
        return Err("该提醒不是重复计划".into());
    }
    Ok(item)
}

impl Request {
    pub(super) fn decode(verb: &str, bytes: &[u8]) -> Result<Self> {
        let body: Value = serde_json::from_slice(bytes).map_err(error)?;
        if !body.is_object() {
            return Err("请求需要一个 JSON 对象".into());
        }
        serde_json::from_value(json!({(verb): body})).map_err(error)
    }

    pub(super) fn validate_for_submit(&self) -> Result<()> {
        if let Self::Add(input) = self {
            input.action()?;
        }
        Ok(())
    }

    pub(super) fn execute(self, db: &mut Store, policy: &UpdatePolicy) -> Result<(Value, bool)> {
        match self {
            Self::Add(input) => {
                let (action, at) = input.action()?;
                crate::apply_change(db, policy, action)?;
                Ok((
                    json!({"ok":true,"id":input.request_id,"title":input.title.trim(),"at":at,"repeat":input.repeat}),
                    true,
                ))
            }
            Self::Find { title, at } => {
                const LIMIT: usize = 20;
                let title = title.trim();
                if title.is_empty() {
                    return Err("请输入要查找的提醒标题或关键词".into());
                }
                let due = at.as_deref().map(parse_time).transpose()?;
                let rows = db.find_pending(title, due, LIMIT + 1)?;
                let truncated = rows.len() > LIMIT;
                let mut items = Vec::new();
                for item in rows.into_iter().take(LIMIT) {
                    items.push(json!({"id":item.id,"title":item.title,"at":local_time(item.due)?,"repeat":period(&item)}));
                }
                Ok((
                    json!({"ok":true,"items":items,"truncated":truncated}),
                    false,
                ))
            }
            Self::Edit {
                id,
                title,
                at,
                scope,
                expected,
            } => {
                if title.is_none() && at.is_none() {
                    return Err("请提供新标题或新时间".into());
                }
                if scope == Scope::Series && title.is_some() {
                    return Err("从本次起修改重复计划仅支持调整时间".into());
                }
                let item = target(db, &id, expected.as_ref(), scope)?;
                let due = at
                    .as_deref()
                    .map(parse_time)
                    .transpose()?
                    .unwrap_or(item.due);
                let title = title.as_deref().unwrap_or(&item.title).trim();
                let at = local_time(due)?;
                let changed = title != item.title || due != item.due;
                if changed {
                    let action = match scope {
                        Scope::Occurrence => Change::Edit {
                            id: id.clone(),
                            title: title.into(),
                            due,
                            centered: None,
                            manual: None,
                        },
                        Scope::Series => Change::Reschedule {
                            id: id.clone(),
                            expected_due: item.due,
                            due,
                        },
                    };
                    crate::apply_change(db, policy, action)?;
                }
                Ok((
                    json!({"ok":true,"id":id,"title":title,"at":at,"scope":scope,"changed":changed}),
                    changed,
                ))
            }
            Self::Delete {
                id,
                scope,
                expected,
            } => {
                let item = target(db, &id, expected.as_ref(), scope)?;
                let at = local_time(item.due)?;
                let action = match scope {
                    Scope::Occurrence => Change::Delete { id: id.clone() },
                    Scope::Series => Change::EndSeries { id: id.clone() },
                };
                crate::apply_change(db, policy, action)?;
                Ok((
                    json!({"ok":true,"id":id,"title":item.title,"at":at,"scope":scope}),
                    true,
                ))
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn retries_create_one_scheduled_reminder_and_reject_id_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("test.db")).unwrap();
        let due = now() + 3_600_000;
        let request = serde_json::json!({
            "requestId": "cc59d1f2-c4fe-486b-b6f8-d0d8af504819",
            "title": "给客户回电话",
            "at": DateTime::from_timestamp_millis(due).unwrap().to_rfc3339(),
            "repeat": "daily"
        });
        let mut input: Add = serde_json::from_value(request).unwrap();
        for _ in 0..2 {
            store.change(input.action().unwrap().0, now()).unwrap();
        }
        input.title = "不同事项".into();
        assert!(store.change(input.action().unwrap().0, now()).is_err());
        assert_eq!(store.next_alarm().unwrap(), Some(due));
        let batch = store.take_due(due).unwrap().center.unwrap();
        assert_eq!(batch.count, 1);
        assert_eq!(batch.message(), "给客户回电话 · 每天");
    }

    fn call(store: &mut Store, verb: &str, body: Value) -> Result<Value> {
        let request = Request::decode(verb, &serde_json::to_vec(&body).unwrap())?;
        request
            .execute(store, &UpdatePolicy::default())
            .map(|(reply, _)| reply)
    }

    #[test]
    fn edit_and_delete_target_one_matching_pending_item() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let due = now() + 3_600_000;
        let at = local_time(due).unwrap();
        for id in ["manual-1", "manual-2"] {
            db.change(
                Change::Create {
                    id: id.into(),
                    title: "回电话".into(),
                    due,
                    repeat_days: 0,
                    hourly: false,
                    monthly: false,
                    centered: Some(false),
                    manual: Some(false),
                },
                now(),
            )
            .unwrap();
        }
        let rows = call(&mut db, "find", json!({"title":"电话","at":at})).unwrap();
        assert_eq!(rows["items"].as_array().unwrap().len(), 2);
        assert_eq!(rows["truncated"], false);
        let original = json!({"title":"回电话","at":at});
        let edit = json!({"id":"manual-1","title":"给陈老师回电话","expected":original});
        assert_eq!(call(&mut db, "edit", edit).unwrap()["at"], at);
        assert!(call(
            &mut db,
            "delete",
            json!({"id":"manual-1","expected":original})
        )
        .is_err());
        assert!(call(
            &mut db,
            "edit",
            json!({"id":"manual-1","scope":"series","at":at})
        )
        .is_err());
        let next_at = local_time(due + 600_000).unwrap();
        let edited = call(&mut db, "edit", json!({"id":"manual-1","at":next_at})).unwrap();
        assert_eq!(edited["title"], "给陈老师回电话");
        let delete = json!({"id":"manual-1","expected":{"at":next_at,"title":edited["title"]}});
        call(&mut db, "delete", delete.clone()).unwrap();
        assert!(call(&mut db, "delete", delete).is_err());
        let rows = call(&mut db, "find", json!({"title":"电话"})).unwrap();
        assert_eq!(rows["items"][0]["id"], "manual-2");
        assert_eq!(rows["items"].as_array().unwrap().len(), 1);
        db.change(
            Change::Complete {
                id: "manual-2".into(),
            },
            now(),
        )
        .unwrap();
        assert!(call(&mut db, "edit", json!({"id":"manual-2","title":"别改"})).is_err());
    }

    #[test]
    fn recurring_scope_controls_which_occurrences_change() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let id = "c959d1f2-c4fe-486b-b6f8-d0d8af504819";
        let due = now() + 3_600_000;
        call(
            &mut db,
            "add",
            json!({"requestId":id,"title":"打卡","at":local_time(due).unwrap(),"repeat":"daily"}),
        )
        .unwrap();
        call(&mut db, "edit", json!({"id":id,"title":"今天晚点打卡"})).unwrap();
        let next = call(&mut db, "find", json!({"title":"打卡"})).unwrap()["items"][1].clone();
        assert_eq!(next["title"], "打卡");
        call(&mut db, "delete", json!({"id":id})).unwrap();
        let at = local_time(parse_time(next["at"].as_str().unwrap()).unwrap() + 600_000).unwrap();
        call(
            &mut db,
            "edit",
            json!({"id":next["id"],"at":at,"scope":"series"}),
        )
        .unwrap();
        assert_eq!(db.next_alarm().unwrap(), Some(parse_time(&at).unwrap()));
        db.change(
            Change::Complete {
                id: next["id"].as_str().unwrap().into(),
            },
            now(),
        )
        .unwrap();
        let head = call(&mut db, "find", json!({"title":"打卡"})).unwrap()["items"][0].clone();
        call(&mut db, "delete", json!({"id":head["id"],"scope":"series"})).unwrap();
        assert_eq!(db.next_alarm().unwrap(), None);
        assert!(db
            .reminder_by_id(next["id"].as_str().unwrap())
            .unwrap()
            .unwrap()
            .done
            .is_some());
    }

    #[test]
    fn vague_or_unsupported_inputs_are_rejected() {
        let mut request = serde_json::json!({
            "requestId": "2b1d9e55-fc96-4afa-bd89-21eb9ee2d30d",
            "title": "打卡", "at": "明天下午"
        });
        assert!(serde_json::from_value::<Add>(request.clone())
            .unwrap()
            .action()
            .is_err());
        request["repeat"] = "weekdays".into();
        assert!(serde_json::from_value::<Add>(request).is_err());
    }
}
