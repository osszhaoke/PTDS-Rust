use crate::ingest::ExtractionToken;
use crate::{Error, Result};

fn is_label(s: &str) -> bool {
    matches!(s, "Length" | "长度" | "Time" | "时长")
}
fn heading(s: &str) -> bool {
    matches!(
        s,
        "Test"
            | "Metric"
            | "Result"
            | "Value"
            | "Unit"
            | "Reference"
            | "Range"
            | "Reference range"
            | "项目"
            | "指标"
            | "结果"
            | "单位"
            | "参考范围"
    )
}
fn reference(s: &str) -> bool {
    let Some((lo, hi)) = s.split_once(['–', '~', '-']) else {
        return false;
    };
    let parse = |s: &str| ptds_core::numeric::Decimal::parse(s.trim()).is_ok();
    parse(lo) && parse(hi)
}
pub(crate) struct Layout {
    pub lines: Vec<(usize, usize, usize)>,
    pub auxiliary: Vec<usize>,
    pub multiple_panels: bool,
}
pub(crate) fn group(
    tokens: &[ExtractionToken],
    r: &[[u32; 4]],
    width: u32,
    date_id: &str,
    offset_id: &str,
) -> Result<Layout> {
    let invalid = || Error::new("SCREEN_MAPPING_REQUIRED");
    let labels: Vec<_> = (0..tokens.len())
        .filter(|i| is_label(&tokens[*i].text))
        .collect();
    if labels.is_empty() {
        return Err(invalid());
    }
    let mut anchors = labels.clone();
    anchors.sort_by_key(|i| r[*i][0]);
    let tolerance = (width / 16).clamp(28, 100);
    let mut panels = vec![r[anchors[0]][0]];
    for i in anchors {
        if r[i][0] > panels[panels.len() - 1] + tolerance {
            panels.push(r[i][0])
        }
    }
    if panels.len() > 2 {
        return Err(invalid());
    }
    let mut aux = Vec::new();
    let mut lines = Vec::new();
    let middle = |i: usize| (f64::from(r[i][1]) + f64::from(r[i][3])) / 2.;
    let midx = |i: usize| (f64::from(r[i][0]) + f64::from(r[i][2])) / 2.;
    let mut consumed = std::collections::BTreeSet::new();
    for (panel, anchor) in panels.iter().enumerate() {
        let end = panels.get(panel + 1).copied().unwrap_or(width);
        let mut order: Vec<_> = labels
            .iter()
            .copied()
            .filter(|i| r[*i][0] >= *anchor && r[*i][0] < end)
            .collect();
        order.sort_by_key(|i| (r[*i][1], r[*i][0]));
        for label in order {
            let height = f64::from(r[label][3] - r[label][1]);
            let mut matches = Vec::new();
            for (unit, t) in tokens.iter().enumerate() {
                if crate::ocr_mapping::exam_field(&tokens[label].text, &t.text).is_none()
                    || r[unit][0] < r[label][2]
                    || r[unit][2] > end
                {
                    continue;
                }
                let slope = (middle(unit) - middle(label)) / (midx(unit) - midx(label));
                if slope.abs() > 0.14 {
                    continue;
                }
                let candidates: Vec<_> = (0..tokens.len())
                    .filter(|i| {
                        let token = &tokens[*i];
                        if r[*i][0] < r[label][2]
                            || r[*i][2] > r[unit][0]
                            || heading(&token.text)
                            || reference(&token.text)
                            || is_label(&token.text)
                            || token.id == date_id
                            || token.id == offset_id
                        {
                            return false;
                        }
                        (middle(*i) - (middle(label) + slope * (midx(*i) - midx(label)))).abs()
                            <= height.max(f64::from(r[*i][3] - r[*i][1])) * 0.55
                    })
                    .collect();
                if let [value] = candidates.as_slice() {
                    matches.push((label, *value, unit, slope.abs()));
                }
            }
            matches.sort_by(|a, b| a.3.total_cmp(&b.3));
            let Some(&(l, v, u, slope)) = matches.first() else {
                return Err(invalid().at(label + 1));
            };
            if matches.get(1).is_some_and(|m| m.3 - slope < 0.018) {
                return Err(invalid().at(label + 1));
            }
            if ![l, v, u].into_iter().all(|i| consumed.insert(i)) {
                return Err(invalid().at(label + 1));
            }
            lines.push((l, v, u));
        }
    }
    for (i, t) in tokens.iter().enumerate() {
        if consumed.contains(&i) || t.id == date_id || t.id == offset_id {
            continue;
        }
        if heading(&t.text) {
            aux.push(i);
            continue;
        }
        if reference(&t.text)
            && lines.iter().any(|&(l, _, u)| {
                let end = panels
                    .iter()
                    .copied()
                    .find(|x| *x > r[l][0] + tolerance)
                    .unwrap_or(width);
                r[i][0] >= r[u][2]
                    && r[i][2] <= end
                    && (middle(u) - middle(i)).abs() <= f64::from(r[u][3] - r[u][1])
            })
        {
            aux.push(i);
            continue;
        }
        return Err(invalid());
    }
    Ok(Layout {
        lines,
        auxiliary: aux,
        multiple_panels: panels.len() > 1,
    })
}
