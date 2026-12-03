use ptds_app::mapped_table::{Encoding, Mapping, parse};
fn map() -> Mapping {
    Mapping {
        encoding: Encoding::Utf8,
        delimiter: ',',
        date: 0,
        metric: 1,
        value: 2,
        unit: 3,
        offset: "+08:00".into(),
    }
}
const SOURCE: &str = "检查日,项目原词,读数,单位,备注\r\n2026/1/4,长度,1.50,cm,\"A\nB\"\r\n2026-01-05,时长,0,ms,\"A,B\"\r\n";
#[test]
#[ignore = "requires captured synthetic PaddleOCR output and its matching PNG"]
fn captured_png_geometry() {
    use serde_json::{Value, json};
    let path = std::path::PathBuf::from(std::env::var_os("PTDS_FILE_OCR_CASES").unwrap());
    let truth: Value =
        serde_json::from_slice(&std::fs::read(path.join("truth.json")).unwrap()).unwrap();
    let identity = json!({"engine_version":"3.7.0","runtime_identity":"PaddlePaddle-3.3.0-CPU","model_identity":"captured-synthetic","config_identity":"same-local-worker"});
    for (name, case) in truth.as_object().unwrap() {
        let bytes = std::fs::read(path.join(format!("{name}.png"))).unwrap();
        let read = std::fs::read(path.join(format!("{name}.json"))).unwrap();
        let result = ptds_app::ocr_mapping::exam_screen(
            bytes,
            serde_json::from_slice(&read).unwrap(),
            &identity,
        );
        if case["expected"] == "REJECT" {
            assert!(result.is_err(), "{name}");
            continue;
        }
        let mut actual = result.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let rows = actual
            .rows
            .iter()
            .map(|r| {
                json!([
                    if r.metric_id == "EXAMPLE.LENGTH" {
                        "Length"
                    } else {
                        "Time"
                    },
                    r.value,
                    r.unit
                ])
            })
            .collect::<Vec<_>>();
        assert_eq!(json!(rows), case["truth"], "{name}");
        if case["truth"].as_array().unwrap().len() == 4 {
            // Coherently swap the two values and their token references; unchanged source geometry must still reject it.
            let extraction = actual.extraction.as_mut().unwrap();
            let other = extraction.mappings[2].value_token.clone();
            extraction.mappings[2].value_token =
                std::mem::replace(&mut extraction.mappings[0].value_token, other);
            assert!(actual.validate().is_err());
        }
    }
}
#[test]
fn mapped_original_replays() {
    let bytes = SOURCE.as_bytes().to_vec();
    let p = parse(bytes.clone(), &map(), &|| false).unwrap();
    assert_eq!(p.bytes, bytes);
    assert_eq!(p.rows[0].value, "1.50");
    assert_eq!(p.rows[0].canonical_value.as_deref(), Some("1.5"));
    assert_eq!(p.rows[0].observed_date, "2026-01-04");
    assert_eq!(p.rows[1].value, "0");
    let l = &p.locations[1];
    assert_eq!((&l.line_start, &l.line_end), (&"2".into(), &"3".into()));
    assert!(
        std::str::from_utf8(
            &bytes[l.byte_start.parse::<usize>().unwrap()..l.byte_end.parse::<usize>().unwrap()]
        )
        .unwrap()
        .ends_with("\"A\nB\"\r\n")
    );
    let mut c = ptds_app::mapped_table::candidate(bytes, &map(), &|| false).unwrap();
    c.validate().unwrap();
    c.rows[0].value = "7".into();
    c.base_rows[0].value = "7".into();
    assert!(c.validate().is_err());
}
#[test]
fn invalid_date_correction_requires_reported_line_and_preserves_original() {
    use ptds_app::mapped_table::{DateEdits, corrected_candidate};
    let raw = SOURCE.replace("2026/1/4", "2026/4/31").into_bytes();
    let mut edits = DateEdits::from([("2".into(), "2026-04-30".into())]);
    let c = corrected_candidate(raw.clone(), &map(), &edits, &|| false).unwrap();
    c.validate().unwrap();
    assert_eq!(c.rows[0].observed_date, "2026-04-30");
    assert_eq!(c.bytes, raw);
    edits.insert("4".into(), "2026-04-29".into());
    assert!(corrected_candidate(raw, &map(), &edits, &|| false).is_err());
}
#[test]
fn mapping_suggestions_bind_order_and_units() {
    use ptds_app::mapped_table::{candidate, options};
    let raw = SOURCE.as_bytes().to_vec();
    let c = candidate(raw.clone(), &map(), &|| false).unwrap();
    let ptds_app::source::Locator::MappedCsvRecord {
        template_key: Some(key),
        ..
    } = &c.base_rows[0].location
    else {
        panic!("missing key")
    };
    let opt = options(&raw, &|| false).unwrap();
    assert_eq!(opt["options"][0]["keys"][3], key.as_str());
    for other in [
        SOURCE.replace("读数,单位", "单位,读数"),
        SOURCE.replace("读数", "单位"),
        SOURCE.replace(",cm,", ",ms,"),
    ] {
        let opt = options(other.as_bytes(), &|| false).unwrap();
        assert!(
            !opt["options"][0]["keys"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == key.as_str())
        );
    }
}
#[cfg(feature = "file-engineering")]
#[test]
fn workbook_physical_coordinates_epoch_formula_and_raw_replay() {
    use ptds_app::workbook::*;
    let root = std::path::PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap())
        .join("fixtures");
    let ordinary = std::fs::read(root.join("writer-3.1.5.xlsx")).unwrap();
    let external = Selection {
        sheet: "体检表".into(),
        header_row: 1,
        date: 0,
        metric: 1,
        value: 2,
        unit: 3,
        offset: "+08:00".into(),
    };
    assert_eq!(
        sheet_names(&ordinary).unwrap()["sheets"],
        serde_json::json!(["体检表", "其他"])
    );
    let check = candidate(ordinary, &external, &|| false).unwrap();
    check.validate().unwrap();
    assert_eq!(
        (
            check.rows[0].value.as_str(),
            check.rows[0].observed_date.as_str()
        ),
        ("1.25", "2026-01-05")
    );
    let raw = std::fs::read(root.join("1900.xlsx")).unwrap();
    let s = Selection {
        sheet: "First".into(),
        header_row: 4,
        date: 3,
        metric: 0,
        value: 1,
        unit: 2,
        offset: "+08:00".into(),
    };
    assert_eq!(
        sheet_names(&raw).unwrap()["sheets"],
        serde_json::json!(["First", "Other"])
    );
    assert_eq!(
        options(&raw, "First", &|| false).unwrap()["options"][0]["header_row"],
        4
    );
    let c = candidate(raw.clone(), &s, &|| false).unwrap();
    c.validate().unwrap();
    assert_eq!(c.rows[0].value, "1.50");
    let mut wrong = s.clone();
    wrong.value = 4;
    let e = candidate(raw.clone(), &wrong, &|| false).err().unwrap();
    assert_eq!(
        (e.code, e.byte_start, e.physical_line),
        ("WORKBOOK_FORMULA_TARGET", Some(4), Some(9))
    );
    assert_eq!(
        candidate(
            std::fs::read(root.join("bad-day.xlsx")).unwrap(),
            &s,
            &|| false
        )
        .err()
        .unwrap()
        .code,
        "INVALID_EXCEL_DATE"
    );
    let c4 = candidate(std::fs::read(root.join("1904.xlsx")).unwrap(), &s, &|| {
        false
    })
    .unwrap();
    assert_ne!(c.rows[0].observed_date, c4.rows[0].observed_date);
    let mut forged = c.clone();
    forged.base_rows[0].value = "2".into();
    assert!(forged.validate().is_err());
}
#[test]
fn mapped_rejects_invalid_units_dates_ambiguous_roles() {
    for bad in [
        SOURCE.replace("2026/1/4", "2026/4/31"),
        SOURCE.replace(",cm,", ",mm,"),
        SOURCE.replace("1.50", "1.2345678"),
        SOURCE.replace("1.50", ""),
        SOURCE.replace("1.50", "1e3"),
    ] {
        assert!(parse(bad.into_bytes(), &map(), &|| false).is_err());
    }
    let dup = b"Date,Metric,Value,Unit,Other\n2026-01-04,Length,1.50,cm,1.50\n";
    let projected = ptds_app::mapped_table::candidate(dup.to_vec(), &map(), &|| false).unwrap();
    projected.validate().unwrap();
    let mut collision = map();
    collision.value = collision.unit;
    assert!(parse(SOURCE.as_bytes().to_vec(), &collision, &|| false).is_err());
}
#[test]
fn mapped_bom_and_tab_preserve_physical_spans() {
    let mut m = map();
    m.delimiter = '\t';
    let mut bytes = vec![239, 187, 191];
    bytes.extend_from_slice("检查日\t项目\t值\t单位\n2026-01-04\t长度\t1.5\tcm\r\n".as_bytes());
    let parsed = parse(bytes, &m, &|| false).unwrap();
    assert!(parsed.bom);
    assert_eq!(parsed.locations[0].byte_start, "3");
    ptds_app::mapped_table::candidate(parsed.bytes, &m, &|| false)
        .unwrap()
        .validate()
        .unwrap();
}
#[cfg(target_os = "macos")]
#[test]
fn mapped_gb_on_mac() {
    let bytes = [
        &b"date\tmetric\tvalue\tunit\n2026-01-04\t"[..],
        &[0xb3, 0xa4, 0xb6, 0xc8],
        b"\t1.50\tcm\n",
    ]
    .concat();
    let mut m = map();
    m.delimiter = '\t';
    m.encoding = Encoding::Gb18030;
    let c = ptds_app::mapped_table::candidate(bytes.clone(), &m, &|| false).unwrap();
    assert_eq!(c.bytes, bytes);
    assert_eq!(c.rows[0].metric_id, "EXAMPLE.LENGTH");
    c.validate().unwrap();
}
