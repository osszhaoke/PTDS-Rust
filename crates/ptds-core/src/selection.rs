use crate::{Error, model::*};
pub fn calculate(
    def: &Definition,
    input: &[Observation],
    explicit: Option<&str>,
    cancel: &dyn Fn() -> bool,
) -> Result<Computed, Error> {
    if input.len() > 10_000 {
        return Err(Error::LimitExceeded);
    }
    let mut selected = Vec::new();
    let mut excluded = Vec::new();
    let mut partition = None;
    for (i, o) in input.iter().enumerate() {
        if i % 256 == 0 && cancel() {
            return Err(Error::Cancelled);
        }
        if o.retracted {
            continue;
        }
        if o.metric_id != def.metric_id || o.unit != def.from_unit {
            return Err(Error::UnitMismatch);
        }
        let key = (o.nature, o.time_key.clone());
        if let Some(ref p) = partition {
            if p != &key {
                return Err(Error::NatureMismatch);
            }
        } else {
            partition = Some(key)
        }
        let reference = InputRef {
            id: o.id.clone(),
            revision: o.revision,
        };
        if explicit.is_none_or(|id| id == o.id) {
            selected.push((o, reference))
        } else {
            excluded.push(reference)
        }
    }
    if explicit.is_some() && selected.is_empty() {
        return Err(Error::InvalidInput);
    }
    let result = match selected.as_slice() {
        [] => ResultValue::Missing,
        [(o, _)] => match o.value {
            Value::Missing => ResultValue::Missing,
            Value::Unknown => ResultValue::Unknown,
            Value::Exact(value) => {
                if def.nonnegative && value.coefficient() < 0 {
                    return Err(Error::InvalidInput);
                }
                let v = value.scale_ratio(def.numerator, def.denominator)?;
                ResultValue::Exact {
                    value: v.value,
                    rounded: v.rounded,
                }
            }
        },
        _ => ResultValue::Conflict,
    };
    Ok(Computed {
        result,
        inputs: selected.into_iter().map(|(_, r)| r).collect(),
        excluded,
    })
}
