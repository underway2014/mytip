import years from "./almanac-data.json";

// Hong Kong Observatory conversion tables, 1901–2100 (UTC+8).
// Each lunar row begins with the month and day on January 1, followed by the
// ordinal days of new months. A negative value denotes a leap month.
const months = "正月 二月 三月 四月 五月 六月 七月 八月 九月 十月 十一月 十二月".split(" ");
const days = "初一 初二 初三 初四 初五 初六 初七 初八 初九 初十 十一 十二 十三 十四 十五 十六 十七 十八 十九 二十 廿一 廿二 廿三 廿四 廿五 廿六 廿七 廿八 廿九 三十".split(" ");
const terms = "小寒 大寒 立春 雨水 惊蛰 春分 清明 谷雨 立夏 小满 芒种 夏至 小暑 大暑 立秋 处暑 白露 秋分 寒露 霜降 立冬 小雪 大雪 冬至".split(" ");

export function almanac(date: Date): string {
  const year = date.getFullYear();
  const row = years[year - 1901];
  if (!row) return "";
  const month = date.getMonth();
  const day = date.getDate();
  const ordinal = 1 + (Date.UTC(year, month, day) - Date.UTC(year, 0, 1)) / 86400000;
  const [lunar, termDays] = row;
  let lunarMonth = lunar[0];
  let lunarDay = lunar[1] + ordinal - 1;
  for (let i = 2; i < lunar.length; i++) {
    const start = Math.abs(lunar[i]);
    if (start > ordinal) break;
    lunarMonth = lunar[i] < 0 ? -Math.abs(lunarMonth) : Math.abs(lunarMonth) % 12 + 1;
    lunarDay = ordinal - start + 1;
  }
  const label = `农历${lunarMonth < 0 ? "闰" : ""}${months[Math.abs(lunarMonth) - 1]}${days[lunarDay - 1]}`;
  for (let i = month * 2; i < month * 2 + 2; i++) {
    if (termDays[i] === day) return `${label} · ${terms[i]}`;
  }
  return label;
}
