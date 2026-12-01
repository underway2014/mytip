import { invoke } from "@tauri-apps/api/core";

export type RepeatDays = 0 | 1 | 7;
export interface Reminder {
  repeatDays: RepeatDays;
  hourly: boolean;
  monthDay: number | null;
  id: string;
  title: string;
  due: number;
  done: number | null;
  notificationFailed: boolean;
  centered: boolean;
  manual: boolean;
}
export type RepeatChoice = RepeatDays | "hourly" | "monthly";
export const repeatLabels = { 0: "不重复", hourly: "每小时", 1: "每天", 7: "每周", monthly: "每月" } as const;
export function repeatChoice(item: Reminder | null): RepeatChoice {
  if (item?.monthDay) return "monthly";
  return item?.hourly ? "hourly" : item?.repeatDays ?? 0;
}
export function repeatTag(item: Reminder) {
  const choice = repeatChoice(item);
  return choice ? repeatLabels[choice] : "";
}
export interface Summary {
  upcoming: Reminder[];
  today: { total: number; overdue: number; completed: number };
  overdue: number;
}
export type View = "card" | "today" | "calendar" | "detail" | "editor" | "overdue";
export type Action =
  | { kind: "reschedule"; id: string; due: number; expectedDue: number }
  | { kind: "create" | "edit"; id: string; title: string; due: number; repeatDays?: RepeatDays; hourly?: boolean; monthly?: boolean; centered?: boolean; manual?: boolean }
  | { kind: "snooze" | "complete" | "delete" | "skip" | "endseries"; id: string };

export const db = {
  repeatRule: (id: string) => invoke<string>("repeat_rule", { id }),
  summary: (day: number[]) => invoke<Summary>("summary", { day }),
  counts: (boundaries: number[]) => invoke<number[]>("counts", { boundaries }),
  page: (start: number, end: number, completed: boolean, index: number) =>
    invoke<{ items: Reminder[]; index: number; pages: number }>("page", {
      start,
      end,
      completed,
      index,
    }),
  change: (action: Action) => invoke<void>("change", { action }),
};
export const shortDate = (d: Date) =>
  `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
export const clock = (t: number) =>
  new Date(t).toLocaleTimeString("zh-CN", {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
  });
export const midnight = (d: Date) =>
  new Date(d.getFullYear(), d.getMonth(), d.getDate());
export const daysAfter = (d: Date, n: number) =>
  new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
// Six Monday-first weeks, plus the exclusive end used by reminder counts.
export function monthBoundaries(day: Date) {
  const first = new Date(day.getFullYear(), day.getMonth(), 1);
  const start = daysAfter(first, -((first.getDay() + 6) % 7));
  return Array.from({ length: 43 }, (_, i) => +daysAfter(start, i));
}
export const weekdays = [
  "周日",
  "周一",
  "周二",
  "周三",
  "周四",
  "周五",
  "周六",
];
export function relative(due: number, now: number) {
  const diff = due - now;
  if (diff <= -60000) return "已逾期";
  if (diff <= 0) return "已到时间";
  if (diff <= 60000) return "1 分钟内";
  if (diff <= 1800000) return `${Math.ceil(diff / 60000)} 分钟后`;
  const day = +midnight(new Date(due)),
    today = midnight(new Date(now));
  return day === +today
    ? "今天"
    : day === +daysAfter(today, 1)
      ? "明天"
      : shortDate(new Date(due));
}
export function localInput(d: Date) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
export function padTimePart(value: string) {
  return /^\d$/.test(value) ? "0" + value : value;
}
