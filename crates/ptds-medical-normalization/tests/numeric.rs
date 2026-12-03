mod common;
use common::{request, resources};
use ptds_medical_contract::*;
use ptds_medical_normalization::preview;
fn result(index: usize, s: &str, unit: &str) -> RowPreview {
    let mut req = request();
    let mut one = req.rows.remove(index);
    one.reviewed_fields.result = s.into();
    one.reviewed_fields.unit = unit.into();
    req.rows = vec![one];
    let rs = resources();
    let mut out = preview(&req, &rs).unwrap();
    out.validate(&req, &rs).unwrap();
    out.rows.remove(0)
}
fn quantity(idx: usize, s: &str, u: &str) -> (ClinicalValue, Conversion) {
    let r = result(idx, s, u);
    assert_eq!(r.status, Status::Eligible, "{s} {:?}", r.reasons);
    let mut c = r.candidates.into_iter().next().unwrap().choice;
    (
        c.typed_value.take().unwrap().value,
        c.conversion.take().unwrap(),
    )
}
#[test]
fn comparison_symbols_and_literal_survive_scale_and_affine() {
    for (prefix, op) in [
        ("<", Operator::Lt),
        ("<=", Operator::Le),
        ("≤", Operator::Le),
        (">", Operator::Gt),
        (">=", Operator::Ge),
        ("≥", Operator::Ge),
    ] {
        let raw = format!(" {prefix} 33.0000 ");
        let (v, c) = quantity(2, &raw, "°F");
        assert_eq!(
            v,
            ClinicalValue::Bound {
                operator: op,
                amount: Rational::reduced(5, 9).unwrap()
            }
        );
        assert_eq!(c.original_operator, prefix);
        assert_eq!(c.original_literal, raw);
        assert_eq!(c.factor.components().unwrap(), (5, 9));
        assert_eq!(c.offset.components().unwrap(), (-160, 9));
        assert_eq!(c.display, "0.5556");
        assert!(c.display_rounded);
    }
    for (v, expected) in [("-40", -40), ("32", 0), ("212", 100)] {
        let (q, trace) = quantity(2, v, "℉");
        assert_eq!(
            q,
            ClinicalValue::Exact {
                amount: Rational::reduced(expected, 1).unwrap()
            }
        );
        assert!(!trace.display_rounded);
    }
}
#[test]
fn half_even_neighbours_never_change_the_exact_endpoint() {
    for (literal, n, d, display) in [
        ("32.000089", 89, 1_800_000, "0"),
        ("32.000090", 1, 20_000, "0"),
        ("32.000091", 91, 1_800_000, "0.0001"),
        ("32.000270", 3, 20_000, "0.0002"),
        ("31.999910", -1, 20_000, "0"),
        ("31.999730", -3, 20_000, "-0.0002"),
    ] {
        let (v, c) = quantity(2, literal, "°F");
        assert_eq!(
            v,
            ClinicalValue::Exact {
                amount: Rational::reduced(n, d).unwrap()
            }
        );
        assert_eq!(c.display, display);
        assert!(c.display_rounded);
    }
}
#[test]
fn numeric_profile_and_restricted_aliases() {
    for (s, code) in [
        ("1000000000000", "PRECISION_LIMIT"),
        ("-9999999999999", "PRECISION_LIMIT"),
        ("0.0000001", "PRECISION_LIMIT"),
        ("+1", "INVALID_DECIMAL"),
        ("01", "INVALID_DECIMAL"),
        ("1e6", "INVALID_DECIMAL"),
        ("1.", "INVALID_DECIMAL"),
        (".5", "INVALID_DECIMAL"),
        ("∞", "INVALID_DECIMAL"),
        ("[1,2]", "INTERVAL_UNSUPPORTED"),
        ("<", "COMPARATOR_INVALID"),
        ("><5", "COMPARATOR_INVALID"),
        ("=5", "COMPARATOR_INVALID"),
    ] {
        let r = result(0, s, "ng/mL");
        assert_eq!(r.status, Status::Unsupported);
        assert_eq!(r.reasons[0].code, code, "{s}");
    }
    for u in ["µg/L", "μg/L", "ug/L"] {
        let (v, _) = quantity(0, "-0.000000", u);
        assert_eq!(
            v,
            ClinicalValue::Exact {
                amount: Rational::reduced(0, 1).unwrap()
            }
        );
    }
    for u in ["MG/L", "µG/L", "ug/l", "NG/mL", "μg/mL"] {
        assert_eq!(result(0, "5", u).reasons[0].code, "UNIT_UNSUPPORTED");
    }
    let (v, _) = quantity(0, "999999999999.999999", "ng/mL");
    assert_eq!(
        v,
        ClinicalValue::Exact {
            amount: Rational::reduced(999_999_999_999_999_999, 1_000_000).unwrap()
        }
    );
}
