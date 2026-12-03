"""Turn positioned source text into reviewable report rows; this module has no OCR or platform dependencies."""
import re
from dataclasses import dataclass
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
    "test": ("test", "analyte", "item", "test name", "investigation", "项目", "检测项目", "检验项目", "项目名称"),
    "result": ("result", "results", "value", "结果", "检测结果", "测定值"),
    "unit": ("unit", "units", "单位", "计量单位"),
    "range": ("reference", "reference range", "normal range", "reference interval", "参考区间", "参考范围", "参考值"),
    "flag": ("flag", "flags", "abnormal", "标记", "标志", "提示", "异常"),
}
KEYS = tuple(HEADERS)
DATE = re.compile(r"(?:\d{4}[-/.年]\s*\d{1,2}[-/.月]\s*\d{1,2}日?)(?:[ T]\d{1,2}:\d{2}(?::\d{2})?)?")
ROLES = {"exam": ("exam date","test date","检查日期","检验日期","检测日期"),
         "collection": ("collection date","collection time","sample date","采样日期","采样时间","采集时间"),
         "report": ("report date","reported at","报告日期","报告时间","出报告时间")}
DATE_LABELS = {label: role for role, labels in ROLES.items() for label in labels}
DATE_LABEL = re.compile("|".join(re.escape(label) for label in sorted(DATE_LABELS,key=len,reverse=True)), re.I)
ANNOTATION = re.compile(r"^(comment|remark|notes?|reviewed by|review|diagnosis|signature|stamp|备注|医生批注|审核意见|诊断|签字|签名|印章)\s*[:：]?",re.I)
QUANTITY = re.compile(r"^(?P<operator><=|>=|≤|≥|<|>|=|＜|＞)?\s*(?P<decimal>[+-]?(?:\d+(?:\.\d*)?|\.\d+))$")


def fold(s):
    return " ".join(normalize("NFKC",s).lower().split()).strip(":： ")


def header(words):
    found = {}
    i = 0
    while i < len(words):
        for count in range(min(3, len(words)-i), 0, -1):
            phrase = fold(" ".join(w.text for w in words[i:i+count]))
            key = next((k for k,names in HEADERS.items() if phrase in names), None)
            if key:
                found[key] = area(words[i:i+count])[0]
                i += count
                break
        else:
            i += 1
    return found if "test" in found and "result" in found and len(found) >= 3 else None


def value_kind(s):
    if not s:
        return {"kind":"EMPTY"}
    m = QUANTITY.fullmatch(s)
    if m:
        op=m.group("operator") or "="
        return {"kind":"NUMBER" if op=="=" else "BOUND","operator":op,"decimal":m.group("decimal")}
    return {"kind":"TEXT"}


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
                      "value":value.group() if value else "", "box":bounds(extent),"page":str(page)})
    return found


def parse_page(words, number, prior=None):
    rows, dates, notes, blocks = [], [], [], []
    groups = lines(words)
    headers = [header(group) for group in groups]
    # A repeated header starts a new table. Inherit columns only for a continuation without one.
    columns = None if any(headers) else prior
    for group, found in zip(groups,headers):
        b=area(group)
        raw=join(group)
        if not raw:
            continue
        box=bounds(b)
        blocks.append({"text":raw,"box":box,"method":group[0].method})
        if found:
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
        ordered=sorted(columns.items(),key=lambda item:item[1])
        gaps=[r[1]-l[1] for l,r in zip(ordered, ordered[1:])]
        # Headers and body share left edges; tolerate a short right-aligned value inside its column.
        cells={key:[] for key in KEYS}
        for word in group:
            left=word.box[0]
            ix=next((i-1 for i in range(1,len(ordered)) if left<ordered[i][1]-min(.023,gaps[i-1]*.18)),len(ordered)-1)
            cells[ordered[ix][0]].append(word)
        fields={k:join(v) for k,v in cells.items()}
        if not fields["test"] or not any(fields[k] for k in KEYS if k!="test"):
            continue
        min_score=min(z.score for z in group)
        rows.append({"key":str(number)+"."+str(len(rows)+1),"page":str(number),"box":box,
            "fields":fields,"cells":{k:bounds(area(v)) for k,v in cells.items() if v},
            "value":value_kind(fields["result"]),"review":"CHECK" if min_score < .90 or not fields["result"] or any(w.occluded for w in group) else "READ",
            "confidence":format(min_score,".3f"),"method":group[0].method})
    next_header=next((h for h in reversed(headers) if h),prior)
    return dict(rows=rows,dates=dates,notes=notes,blocks=blocks), next_header
