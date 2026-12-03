"""Turn positioned source text into reviewable report rows; this module has no OCR or platform dependencies."""
import re
from dataclasses import dataclass, replace
from datetime import datetime
from statistics import median
from unicodedata import normalize
from report_marks import label_kind


@dataclass(frozen=True)
class Word:
    text: str
    box: tuple
    score: float
    method: str
    occluded: bool = False

    @property
    def y(self):
        return (self.box[1] + self.box[3]) / 2


def area(words):
    return (min(x.box[0] for x in words), min(x.box[1] for x in words),
            max(x.box[2] for x in words), max(x.box[3] for x in words))


def bounds(box):
    return [str(max(0, min(10000, round(n * 10000)))) for n in box]


def join(words):
    if not words:
        return ""
    out = words[0].text
    last = words[0]
    for w in words[1:]:
        size = max(w.box[3]-w.box[1], last.box[3]-last.box[1])
        tight = w.box[0]-last.box[2] <= max(.001, .16*size)
        out += ("" if tight else " ") + w.text
        last = w
    return out.strip()


def lines(words):
    groups = []
    for w in sorted(words, key=lambda item: (item.y, item.box[0])):
        h = w.box[3] - w.box[1]
        if groups and abs(w.y - median(z.y for z in groups[-1])) < max(.002, h*.6):
            groups[-1].append(w)
        else:
            groups.append([w])
    return [sorted(group, key=lambda item: item.box[0]) for group in groups]


HEADERS = {
    "test": ("test", "analyte", "item", "test name", "investigation", "项目", "检测项目", "检验项目", "项目名称", "检验名称", "检测名称", "检验项目名称", "检测项目名称", "检验指标", "检查项目"),
    "result": ("result", "results", "value", "结果", "检测结果", "测定值", "检验结果", "测定结果", "检测值", "结果值"),
    "unit": ("unit", "units", "单位", "计量单位"),
    "range": ("reference", "reference range", "normal range", "reference interval", "参考区间", "参考范围", "参考值", "参考值范围", "参考值区间", "参考限", "生物参考区间"),
    "flag": ("flag", "flags", "abnormal", "标记", "标志", "提示", "异常", "异常标志", "异常标记", "结果标识", "异常提示"),
}
KEYS = tuple(HEADERS)
DATE = re.compile(
    r"(?<!\d)(?P<year>\d{4})[-/.年]\s*(?P<month>\d{1,2})[-/.月]\s*(?P<day>\d{1,2})(?P<day_mark>日?)"
    r"(?:(?P<space>[ T]*)(?P<hour>\d{1,2}):(?P<minute>\d{2})(?::(?P<second>\d{2}))?)?(?![\d:])"
)
ROLES = {"exam": ("exam date","test date","检查日期","检验日期","检测日期","检查时间","检验时间"),
         "collection": ("collection date","collection time","sample date","采样日期","采样时间","采集时间","采样日期时间","标本采集时间"),
         "report": ("report date","reported at","报告日期","报告时间","出报告时间")}
DATE_LABELS = {label: role for role, labels in ROLES.items() for label in labels}
DATE_LABEL = re.compile("|".join(re.escape(label) for label in sorted(DATE_LABELS,key=len,reverse=True)), re.I)
ANNOTATION = re.compile(r"^(comment|remark|notes?|reviewed by|review|diagnosis|signature|stamp|备注|医生批注|审核意见|诊断|签字|签名|印章)\s*[:：]?",re.I)
QUANTITY = re.compile(r"^(?P<operator><=|>=|≤|≥|<|>|=|＜|＞)?\s*(?P<decimal>[+-]?(?:\d+(?:\.\d*)?|\.\d+))$")


def fold(s):
    return " ".join(normalize("NFKC",s).lower().split()).strip(":： ")


HEADER_ALIASES = {alias: key for key, names in HEADERS.items() for alias in names}
HEADING = re.compile("|".join(re.escape(alias) for alias in sorted(HEADER_ALIASES, key=len, reverse=True)), re.I)


def heading_parts(word):
    """An OCR box may contain two adjacent column headings, with no printed separator."""
    raw = word.text.strip()
    if fold(raw) in HEADER_ALIASES or len(raw) > 100:
        return [word]
    pieces = []
    start = 0
    while start < len(raw):
        match = HEADING.match(raw, start)
        if not match:
            return [word]
        pieces.append(match)
        start = match.end()
        while start < len(raw) and raw[start].isspace():
            start += 1
    if len(pieces) < 2:
        return [word]
    x, top, right, bottom = word.box
    step = (right - x) / len(raw)
    return [replace(word, text=m.group(), box=(x+m.start()*step, top, x+m.end()*step, bottom)) for m in pieces]


def header(words):
    # Recognise separately positioned headings, including Chinese glyphs split by a PDF.
    columns = []
    words = [piece for word in words for piece in heading_parts(word)]
    i = 0
    while i < len(words):
        for count in range(min(7, len(words)-i), 0, -1):
            tokens = words[i:i+count]
            if any(b.box[0]-a.box[2] > .035 for a,b in zip(tokens,tokens[1:])):
                continue
            phrase = fold(" ".join(w.text for w in tokens))
            phrase = re.sub(r"(?<=[\u3400-\u9fff])\s+(?=[\u3400-\u9fff])", "", phrase)
            if phrase in HEADER_ALIASES:
                columns.append((HEADER_ALIASES[phrase], area(tokens)[0]))
                i += count
                break
        else:
            i += 1
    identified = {key for key, _ in columns}
    if not {"test", "result"} <= identified:
        return [] if len(identified) >= 3 and identified & {"test", "result"} else None
    # A repeated test heading starts another independent table on the same line.
    panels = [{}]
    for key,left in columns:
        if key == "test" and "test" in panels[-1]:
            panels.append({})
        if key in panels[-1]:
            return []  # ambiguous layout invalidates inherited columns
        panels[-1][key] = left
    return panels if all("test" in p and "result" in p for p in panels) else []


def value_kind(s):
    if not s:
        return {"kind":"EMPTY"}
    m = QUANTITY.fullmatch(s)
    if m:
        op=m.group("operator") or "="
        return {"kind":"NUMBER" if op=="=" else "BOUND","operator":op,"decimal":m.group("decimal")}
    return {"kind":"TEXT"}


def date_value(match):
    if not match:
        return ""
    hour = match["hour"]
    if hour and not match["space"] and not match["day_mark"] and (len(match["day"]) != 2 or len(hour) != 2):
        return ""  # Three adjacent digits have two possible day/hour splits.
    try:
        instant = datetime(int(match["year"]), int(match["month"]), int(match["day"]), int(hour or 0),
                           int(match["minute"] or 0), int(match["second"] or 0))
    except ValueError:
        return ""
    pattern = "%Y-%m-%d"
    if hour:
        pattern += " %H:%M:%S" if match["second"] else " %H:%M"
    return instant.strftime(pattern)


def date_fields(group, raw, page):
    """Locate each labelled date in its own column, even when OCR merged two cells."""
    labels = list(DATE_LABEL.finditer(raw))
    if not labels:
        return []
    spans = []
    position = 0
    for word in group:
        start = raw.find(word.text, position)
        if start >= 0:
            position = start + len(word.text)
            spans.append((start, position, word))
    found = []
    for n, label in enumerate(labels):
        end = labels[n + 1].start() if n + 1 < len(labels) else len(raw)
        value = DATE.search(raw, label.end(), end)
        last = value.end() if value else label.end()
        pieces = []
        for left, right, word in spans:
            if left >= last or right <= label.start():
                continue
            length = right - left
            x, y, xmax, ymax = word.box
            x1 = x + (xmax-x) * max(0,label.start()-left) / length
            x2 = x + (xmax-x) * min(length,last-left) / length
            pieces.append((x1,y,x2,ymax))
        if not pieces:
            continue
        extent = (min(p[0] for p in pieces),min(p[1] for p in pieces),
                  max(p[2] for p in pieces),max(p[3] for p in pieces))
        found.append({"role":DATE_LABELS[label.group().lower()], "raw":raw[label.start():last],
                      "value":date_value(value), "box":bounds(extent),"page":str(page)})
    return found


NUMERIC_PREFIX = re.compile(r"^\s*(?:[<>=≤≥＜＞]|[+-]?(?:\d|\.\d))")
TRAILING_INTERVAL = re.compile(r"\s+(?:[<>≤≥]=?\s*[+-]?\d|[+-]?\d+(?:\.\d+)?\s*[-~–—至]\s*[+-]?\d)")


def uncertain_columns(ordered, cells):
    """Identify conflicting field boundaries. OCR confidence alone cannot establish column membership."""
    suspect = set()
    for i, (key, _) in enumerate(ordered):
        for word in cells[key]:
            if word.method == "OCR":
                for neighbor, anchor in ordered[i+1:]:
                    if word.box[2] > anchor + .002:
                        suspect.update((key, neighbor))
    result = join(cells["result"])
    if NUMERIC_PREFIX.match(result) and value_kind(result)["kind"] == "TEXT":
        suspect.add("result")
    if TRAILING_INTERVAL.search(join(cells["unit"])) and not cells["range"]:
        suspect.update(("unit", "range"))
    return suspect


def parse_page(words, number, prior=None, reread=None):
    rows, dates, notes, blocks = [], [], [], []
    groups = lines(words)
    headers = [header(group) for group in groups]
    # A repeated header starts a new table. Inherit columns only for a continuation without one.
    columns = None if any(h is not None for h in headers) else prior
    for group, found in zip(groups,headers):
        b=area(group)
        raw=join(group)
        if not raw:
            continue
        box=bounds(b)
        blocks.append({"text":raw,"box":box,"method":group[0].method})
        if found is not None:
            columns=found
            continue
        kind=label_kind(raw)
        if kind or ANNOTATION.match(raw):
            note={"text":raw,"box":box,"page":str(number)}
            if kind:
                note["kind"]=kind
            notes.append(note)
            columns=None
            continue
        metadata=date_fields(group,raw,number)
        if metadata:
            dates.extend(metadata)
            continue
        if not columns:
            continue
        # Split before assigning cells; anchors and provenance stay inside their own panel.
        cuts = [min(panel.values())-.012 for panel in columns[1:]]
        panels = [[] for _ in columns]
        for word in group:
            index = sum(word.box[0] >= x for x in cuts)
            panels[index].append(word)
        for panel, part, panel_end in zip(columns, panels, [*cuts, 1.]):
            if not part:
                continue
            ordered=sorted(panel.items(),key=lambda item:item[1])
            gaps=[r[1]-l[1] for l,r in zip(ordered, ordered[1:])]
            cells={key:[] for key in KEYS}
            for word in part:
                left=word.box[0]
                ix=next((i-1 for i in range(1,len(ordered)) if left<ordered[i][1]-min(.023,gaps[i-1]*.18)),len(ordered)-1)
                cells[ordered[ix][0]].append(word)
            suspect = uncertain_columns(ordered, cells)
            if suspect and reread and all(w.method == "OCR" for w in part):
                recovered = reread(suspect, ordered, part, panel_end)
                if recovered:
                    cells.update({k: [w] for k, w in recovered.items()})
                    suspect = uncertain_columns(ordered, cells)
            fields={k:join(v) for k,v in cells.items()}
            if not fields["test"] or not any(fields[k] for k in KEYS if k!="test"):
                continue
            score=min(z.score for z in part + [w for col in cells.values() for w in col])
            uncertain=bool(suspect) or score<.90 or len(panel)<3 or not fields["result"] or any(w.occluded for w in part)
            rows.append({"key":str(number)+"."+str(len(rows)+1),"page":str(number),"box":bounds(area(part)),
                "fields":fields,"cells":{k:bounds(area(v)) for k,v in cells.items() if v},
                "value":value_kind(fields["result"]),"review":"CHECK" if uncertain else "READ",
                "confidence":format(score,".3f"),"method":part[0].method})
    next_header=next((h for h in reversed(headers) if h is not None),prior)
    return dict(rows=rows,dates=dates,notes=notes,blocks=blocks), next_header
