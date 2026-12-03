use ptds_app::{canonical, csv_input, definitions, time_profile};
fn valid() -> Vec<u8> {
    include_bytes!("../../../tests/fixtures/r01/valid-duration.csv").to_vec()
}
fn parse(b: Vec<u8>) -> ptds_app::Result<csv_input::Parsed> {
    csv_input::parse(b, &definitions().unwrap(), &|| false)
}
#[test]
fn both_resources_and_independent_dimensions() {
    let defs = definitions().unwrap();
    let expected = [
        ("EXAMPLE.DURATION", "duration"), ("EXAMPLE.LENGTH", "length"),
        ("ACTIVITY.STEPS", "count"), ("SLEEP.PERIOD_DURATION", "duration"),
    ];
    assert_eq!(defs.len(), expected.len());
    for (metric, dimension) in expected {
        let d = defs.iter().find(|d| d.metric_id == metric).unwrap();
        assert_eq!(d.validate().unwrap().dimension, dimension);
    }
    let p = parse(valid()).unwrap();
    assert_eq!(p.source_kind, "CSV");
    assert_eq!(p.rows[0].nature, "SYNTHETIC");
    assert_eq!(p.rows[0].trust_tier, "UNASSESSED");
    assert_eq!(p.rows[0].canonical_value.as_deref(), Some("1500"));
}
#[test]
fn exact_byte_and_physical_positions() {
    let b = include_bytes!("../../../tests/fixtures/r01/positions.csv").to_vec();
    let p = parse(b.clone()).unwrap();
    assert!(p.bom);
    let expected = [
        (3, 119, 1, 1, "HEADER"),
        (119, 121, 2, 2, "GAP"),
        (121, 201, 3, 4, "DATA"),
        (201, 202, 5, 5, "GAP"),
        (202, 270, 6, 6, "DATA"),
    ];
    assert_eq!(p.locations.len(), expected.len());
    for (loc, (start, end, first, last, kind)) in p.locations.iter().zip(expected) {
        assert_eq!(loc.byte_start, start.to_string());
        assert_eq!(loc.byte_end, end.to_string());
        assert_eq!(loc.line_start, first.to_string());
        assert_eq!(loc.line_end, last.to_string());
        assert_eq!(loc.kind, kind);
    }
    assert_eq!(p.rows[0].note, "first\r\nsecond");
    assert_eq!(p.bytes, b);
    assert!(matches!(&p.rows[1].location, ptds_app::source::Locator::CsvRecord { span } if span.ordinal == "2" && span == &p.locations[4]));
}
#[test]
fn malformed_encodings_quotes_and_columns_rejected() {
    for b in [
        b"\xff".to_vec(),
        b"\xff\xfeh\0".to_vec(),
        [valid(), b"\0".to_vec()].concat(),
        String::from_utf8(valid())
            .unwrap()
            .replace("fixture", "bad\rline")
            .into_bytes(),
        String::from_utf8(valid())
            .unwrap()
            .replace("fixture", "bad\"quote")
            .into_bytes(),
        String::from_utf8(valid())
            .unwrap()
            .replace("fixture", "\"unclosed")
            .into_bytes(),
        String::from_utf8(valid())
            .unwrap()
            .replace("fixture", "\"closed\"junk")
            .into_bytes(),
        String::from_utf8(valid())
            .unwrap()
            .replace("metric_id,", "bad,")
            .into_bytes(),
        String::from_utf8(valid())
            .unwrap()
            .replace("fixture", "a,b")
            .into_bytes(),
    ] {
        assert!(parse(b).is_err())
    }
}
#[test]
fn bad_row_whole_batch_not_silently_dropped() {
    let mut b = valid();
    b.extend(b"EXAMPLE.DURATION,EXACT,garbage,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,bad\n");
    assert!(parse(b).is_err());
    assert!(parse(csv_input::HEADER.join(",").into_bytes()).is_err())
}
#[test]
fn support_domain_and_cancellation() {
    assert!(parse(vec![b'x'; csv_input::MAX_BYTES + 1]).is_err());
    let v = String::from_utf8(valid()).unwrap();
    assert!(parse(v.replace("fixture", &"x".repeat(1025)).into_bytes()).is_err());
    let mut b = csv_input::HEADER.join(",").into_bytes();
    b.push(b'\n');
    let row = b"EXAMPLE.DURATION,MISSING,,ms,UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n";
    for _ in 0..10_000 {
        b.extend(row)
    }
    assert_eq!(parse(b.clone()).unwrap().rows.len(), 10_000);
    b.extend(row);
    assert!(parse(b).is_err());
    assert_eq!(
        csv_input::parse(valid(), &definitions().unwrap(), &|| true)
            .unwrap_err()
            .code,
        "CANCELLED"
    )
}
#[test]
fn nature_and_trust_not_inferred() {
    let v = String::from_utf8(valid()).unwrap();
    assert_eq!(
        parse(v.replace("SYNTHETIC", "REAL").into_bytes())
            .unwrap_err()
            .code,
        "NATURE_NOT_ADMITTED"
    );
    assert!(parse(v.replace("UNASSESSED,,", "DECLARED,,").into_bytes()).is_err());
    let p = parse(v.replace("UNASSESSED,,", "DECLARED,claimed,").into_bytes()).unwrap();
    assert_eq!(p.rows[0].trust_tier, "DECLARED");
    assert_eq!(p.rows[0].nature, "SYNTHETIC");
}
#[test]
fn strict_missing_numeric_and_units() {
    let v = String::from_utf8(valid()).unwrap();
    for (a, b) in [
        ("EXACT,1500", "MISSING,1500"),
        ("EXACT,1500", "EXACT,"),
        ("1500", "0.0000001"),
        ("1500", "<5"),
        ("1500", "-1"),
        ("1500", "1e3"),
        ("ms", "cm"),
    ] {
        assert!(parse(v.replace(a, b).into_bytes()).is_err())
    }
    let p = parse(v.replace("EXACT,1500", "UNKNOWN,").into_bytes()).unwrap();
    assert_eq!(p.rows[0].canonical_value, None);
}
#[test]
fn same_content_rows_are_retained() {
    let mut b = valid();
    let row = String::from_utf8(valid())
        .unwrap()
        .lines()
        .nth(1)
        .unwrap()
        .to_owned();
    b.extend(row.bytes());
    assert_eq!(parse(b).unwrap().rows.len(), 2)
}
#[test]
fn utc_order_and_equal_instants() {
    let a = time_profile::key("INSTANT", "2026-11-11T00:00:00+08:00", "", "").unwrap();
    let b = time_profile::key("INSTANT", "2026-11-10T16:00:00Z", "", "").unwrap();
    assert_eq!(a, b);
    let early = time_profile::key("INSTANT", "2026-11-11T00:00:00+14:00", "", "").unwrap();
    let late = time_profile::key("INSTANT", "2026-11-10T23:00:00-10:00", "", "").unwrap();
    assert!(early[2..].parse::<i64>().unwrap() < late[2..].parse::<i64>().unwrap());
}
#[test]
fn time_roles_reject_unsupported() {
    assert_eq!(time_profile::key("UNKNOWN", "", "", "").unwrap(), "UNKNOWN");
    assert_ne!(
        time_profile::key("DATE", "", "2026-11-11", "+08:00").unwrap(),
        time_profile::key("DATE", "", "2026-11-11", "Z").unwrap()
    );
    for s in [
        "2026-11-11T00:00:60Z",
        "2026-11-11T24:00:00Z",
        "2026-11-11T00:00:00-00:00",
        "2026-11-11T00:00:00+14:01",
        "2026-11-11T00:00:00.1234567Z",
        "2026-11-11 00:00:00Z",
        "0000-01-01T00:00:00Z",
        "0001-01-01T00:00:00+14:00",
    ] {
        assert!(time_profile::key("INSTANT", s, "", "").is_err(), "{s}")
    }
    assert!(time_profile::key("DATE", "", "2026-02-30", "Z").is_err());
    assert!(time_profile::key("UNKNOWN", "2026-11-11T00:00:00Z", "", "").is_err());
}
#[test]
fn canonical_exact_bytes_and_domain_separation() {
    let v = serde_json::json!({"z":null,"a":"x\n\t\"\\中","b":true,"d":"1.5"});
    let b = canonical::bytes(&v).unwrap();
    assert_eq!(
        b,
        String::from("{\"a\":\"x\\u000a\\u0009\\\"\\\\中\",\"b\":true,\"d\":\"1.5\",\"z\":null}")
            .into_bytes()
    );
    assert_eq!(canonical::parse(&b).unwrap(), v);
    assert_ne!(
        canonical::digest("preview/1", &v).unwrap(),
        canonical::digest("command/1", &v).unwrap()
    );
    assert_eq!(
        canonical::sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
#[test]
fn json_rejects_duplicate_numbers_unknown_keys_and_depth() {
    for b in [
        b"{\"x\":\"1\",\"x\":\"2\"}".as_slice(),
        b"{\"x\":1}",
        b"null null",
        b"\xef\xbb\xbf{}",
    ] {
        assert!(canonical::parse(b).is_err())
    }
    let nested = format!("{}null{}", "[".repeat(18), "]".repeat(18));
    assert!(canonical::parse(nested.as_bytes()).is_err());
    let mut d = canonical::value(&definitions().unwrap()[0]).unwrap();
    d["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<ptds_app::Definition>(d).is_err());
}

#[test]
fn streamed_digest_preserves_canonical_bytes_across_buffer_boundaries() {
    let controls: String = (0u8..32).map(char::from).collect();
    for size in [0, 32767, 32768, 32769, 65537] {
        let value = serde_json::json!({"z": ["跨日🌙", controls, null, false], "a": "x".repeat(size)});
        let canonical_bytes = canonical::bytes(&value).unwrap();
        let expected = [b"preview/1\0".as_slice(), &canonical_bytes].concat();
        assert_eq!(canonical::digest("preview/1", &value).unwrap(), canonical::sha256(&expected));
    }
}
