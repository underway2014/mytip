// A civil timestamp preserves the original wall-clock time across DST and snoozes.
use crate::store::Result;
use chrono::{
    DateTime, Datelike, Days, Duration, Local, MappedLocalTime, Months, NaiveDateTime, TimeZone,
    Timelike,
};

pub fn utc(time: i64) -> Result<NaiveDateTime> {
    DateTime::from_timestamp_millis(time)
        .map(|t| t.naive_utc())
        .ok_or_else(|| "重复时间超出范围".into())
}

pub fn civil(time: i64) -> Result<NaiveDateTime> {
    DateTime::from_timestamp_millis(time)
        .map(|t| t.with_timezone(&Local).naive_local())
        .ok_or_else(|| "重复时间超出范围".into())
}

pub fn resolve(nominal: NaiveDateTime) -> Result<i64> {
    // During a spring-forward gap, advance to the first valid wall minute.
    // During a fall-back overlap, fire once at the earlier instant.
    let mut local = nominal;
    for _ in 0..=1440 {
        match Local.from_local_datetime(&local) {
            MappedLocalTime::Single(time) => return Ok(time.timestamp_millis()),
            MappedLocalTime::Ambiguous(a, b) => {
                return Ok(a.timestamp_millis().min(b.timestamp_millis()))
            }
            MappedLocalTime::None => {
                local = local
                    .with_second(0)
                    .and_then(|t| t.with_nanosecond(0))
                    .and_then(|t| t.checked_add_signed(Duration::minutes(1)))
                    .ok_or("重复日期超出范围")?;
            }
        }
    }
    Err("无法换算本地重复时间".into())
}

fn next_monthly(
    anchor: NaiveDateTime,
    day: u32,
    now: NaiveDateTime,
    at: i64,
) -> Result<(NaiveDateTime, i64)> {
    // Jump directly to the first eligible month, even after years offline.
    let following = anchor
        .date()
        .with_day(1)
        .and_then(|date| date.checked_add_months(Months::new(1)))
        .ok_or("重复日期超出范围")?;
    let mut month = following.max(now.date().with_day(1).ok_or("重复日期超出范围")?);
    loop {
        let nominal = month
            .with_day(day.min(u32::from(month.num_days_in_month())))
            .ok_or("每月重复日期无效")?
            .and_time(anchor.time());
        let due = resolve(nominal)?;
        if due > at {
            return Ok((nominal, due));
        }
        month = month
            .checked_add_months(Months::new(1))
            .ok_or("重复日期超出范围")?;
    }
}

pub fn next(
    anchor: NaiveDateTime,
    days: u32,
    hourly: bool,
    month_day: Option<u32>,
    at: i64,
) -> Result<(NaiveDateTime, i64)> {
    if hourly {
        // Fixed elapsed time also preserves the phase through DST and time-zone changes.
        const HOUR: i64 = 3_600_000;
        let due = anchor.and_utc().timestamp_millis();
        let steps = at.saturating_sub(due).max(0) / HOUR + 1;
        let next = steps
            .checked_mul(HOUR)
            .and_then(|offset| due.checked_add(offset))
            .ok_or("重复时间超出范围")?;
        return Ok((utc(next)?, next));
    }
    let now = civil(at)?;
    if let Some(day) = month_day {
        return next_monthly(anchor, day, now, at);
    }
    if days == 0 {
        return Err("重复周期无效".into());
    }
    let elapsed = (now.date() - anchor.date()).num_days().max(0) as u64;
    let step = u64::from(days);
    let mut offset = (elapsed / step).max(1) * step;
    loop {
        let nominal = anchor
            .checked_add_days(Days::new(offset))
            .ok_or("重复日期超出范围")?;
        let due = resolve(nominal)?;
        if due > at {
            return Ok((nominal, due));
        }
        offset += step;
    }
}

// Number of original periods between two generated occurrences, including skips.
pub fn periods_between(
    first: NaiveDateTime,
    later: NaiveDateTime,
    days: u32,
    hourly: bool,
    monthly: bool,
) -> i64 {
    if hourly {
        return (later - first).num_hours();
    }
    if monthly {
        return (i64::from(later.year()) - i64::from(first.year())) * 12
            + i64::from(later.month0())
            - i64::from(first.month0());
    }
    (later.date() - first.date()).num_days() / i64::from(days)
}

pub fn at_period(
    first: NaiveDateTime,
    periods: u32,
    days: u32,
    hourly: bool,
    month_day: Option<u32>,
) -> Result<(NaiveDateTime, i64)> {
    let planned = if hourly {
        first.checked_add_signed(Duration::hours(i64::from(periods)))
    } else if let Some(day) = month_day {
        first
            .date()
            .with_day(1)
            .and_then(|date| date.checked_add_months(Months::new(periods)))
            .and_then(|month| month.with_day(day.min(u32::from(month.num_days_in_month()))))
            .map(|date| date.and_time(first.time()))
    } else {
        first.checked_add_days(Days::new(u64::from(days) * u64::from(periods)))
    }
    .ok_or("重复日期超出范围")?;
    let due = if hourly {
        planned.and_utc().timestamp_millis()
    } else {
        resolve(planned)?
    };
    Ok((planned, due))
}
