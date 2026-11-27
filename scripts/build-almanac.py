"""Rebuild the offline almanac from HKO's T1901c.txt through T2100c.txt files."""
import argparse
from datetime import date, timedelta
import json
from pathlib import Path
import re

MONTHS = "正月 二月 三月 四月 五月 六月 七月 八月 九月 十月 十一月 十二月".split()
DAYS = "初一 初二 初三 初四 初五 初六 初七 初八 初九 初十 十一 十二 十三 十四 十五 十六 十七 十八 十九 二十 廿一 廿二 廿三 廿四 廿五 廿六 廿七 廿八 廿九 三十".split()
TERMS = "小寒 大寒 立春 雨水 驚蟄 春分 清明 穀雨 立夏 小滿 芒種 夏至 小暑 大暑 立秋 處暑 白露 秋分 寒露 霜降 立冬 小雪 大雪 冬至".split()
ROW = re.compile(r"^\s*(\d+)年\s*(\d+)月\s*(\d+)日\s+(\S+)\s+星期\S\s*(\S*)")


def build(directory):
    result = []
    lunar_month = 11  # 1901-01-01 is lunar November 11.
    for year in range(1901, 2101):
        lines = (directory / f"T{year}c.txt").read_text(encoding="utf-8-sig").splitlines()
        first = date(year, 1, 1)
        ordinal = 0
        lunar, terms = [], []
        for line in lines:
            match = ROW.match(line)
            if not match:
                continue
            y, m, d, label, term = match.groups()
            current = date(int(y), int(m), int(d))
            if current != first + timedelta(days=ordinal):
                raise ValueError(f"Missing or out-of-order date at {current}")
            ordinal += 1
            if label.endswith("月"):
                number = MONTHS.index(label.removeprefix("閏")) + 1
                leap = label.startswith("閏")
                if number != (abs(lunar_month) if leap else abs(lunar_month) % 12 + 1):
                    raise ValueError(f"Unexpected lunar month at {current}")
                lunar_month = -number if leap else number
                lunar_day = 1
                if ordinal > 1:
                    lunar.append(-ordinal if leap else ordinal)
            else:
                lunar_day = DAYS.index(label) + 1
            if ordinal == 1:
                lunar.extend([lunar_month, lunar_day])
            if term:
                if term != TERMS[len(terms)] or current.month != len(terms) // 2 + 1:
                    raise ValueError(f"Unexpected solar term at {current}")
                terms.append(current.day)
        if ordinal != (date(year + 1, 1, 1) - first).days or len(terms) != 24:
            raise ValueError(f"Incomplete conversion table for {year}")
        result.append(json.dumps([lunar, terms]))
    return "[\n" + ",\n".join("  " + row for row in result) + "\n]\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    dest = Path(__file__).resolve().parents[1] / "src" / "almanac-data.json"
    dest.write_text(build(args.directory), encoding="utf-8")
