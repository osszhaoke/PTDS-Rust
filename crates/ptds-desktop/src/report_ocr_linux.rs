//! Optional Linux desktop backend. The distribution supplies Tesseract and English traineddata.
use super::*;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;

fn parse_tsv(data: &[u8], image: &Raster<'_>) -> OcrResult<Vec<Line>> {
    let tsv = std::str::from_utf8(data).map_err(|_| "OCR_SCHEMA")?;
    let mut rows = tsv.lines();
    if rows.next() != Some("level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext") {
        return Err("OCR_SCHEMA");
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut last_line = None;
    for row in rows {
        let fields: Vec<_> = row.splitn(12, '\t').collect();
        if fields.len() != 12 { return Err("OCR_SCHEMA"); }
        let word = fields[11].trim();
        if fields[0] != "5" || word.is_empty() { continue; }
        let number = |i: usize| fields[i].parse::<usize>().map_err(|_| "OCR_SCHEMA");
        let (x, y, width, height) = (number(6)?, number(7)?, number(8)?, number(9)?);
        let (right, bottom) = (x.checked_add(width).ok_or("OCR_SCHEMA")?, y.checked_add(height).ok_or("OCR_SCHEMA")?);
        if width == 0 || height == 0 || right > image.width || bottom > image.height { return Err("OCR_SCHEMA"); }
        let bounds = [(x*10_000/image.width) as u16, (y*10_000/image.height) as u16,
            (right*10_000).div_ceil(image.width) as u16, (bottom*10_000).div_ceil(image.height) as u16];
        let key = [fields[1], fields[2], fields[3], fields[4]];
        if last_line == Some(key) {
            let entry = lines.last_mut().ok_or("OCR_SCHEMA")?;
            entry.text.push(' ');
            entry.text.push_str(word);
            entry.bounds = [entry.bounds[0].min(bounds[0]),entry.bounds[1].min(bounds[1]),
                entry.bounds[2].max(bounds[2]),entry.bounds[3].max(bounds[3])];
        } else {
            if lines.len() >= 512 { return Err("REPORT_TEXT_LIMIT"); }
            lines.push(Line { text: word.to_owned(), bounds });
            last_line = Some(key);
        }
    }
    Ok(lines)
}

pub(super) fn read(image: &Raster<'_>, deadline: &Deadline<'_>) -> OcrResult<Reading> {
    let mut child = Command::new("/usr/bin/tesseract")
        .args(["stdin", "stdout", "-l", "eng", "--psm", "6", "-c", "tessedit_create_tsv=1"])
        .env_clear().env("LC_ALL","C").env("OMP_THREAD_LIMIT","1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_| "REPORT_MODEL_UNAVAILABLE")?;
    let mut input = child.stdin.take().expect("piped stdin");
    let output = child.stdout.take().expect("piped stdout");
    let data = thread::scope(|scope| {
        let writing = scope.spawn(move || {
            write!(input, "P5\n{} {}\n255\n", image.width, image.height)?;
            input.write_all(image.pixels)
        });
        let reading = scope.spawn(move || {
            let mut data = Vec::new();
            output.take(MAX_OUTPUT as u64 + 1).read_to_end(&mut data)?;
            Ok::<_, std::io::Error>(data)
        });
        let status = loop {
            let pending = deadline.check().and_then(|()| child.try_wait().map_err(|_| "REPORT_READER_FAILED"));
            match pending {
                Ok(Some(status)) => break status,
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(reason) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(reason);
                }
            }
        };
        let data = reading.join().map_err(|_| "REPORT_READER_FAILED")?.map_err(|_| "REPORT_READER_FAILED")?;
        if data.len() > MAX_OUTPUT { return Err("REPORT_TEXT_LIMIT"); }
        if !status.success() { return Err("REPORT_MODEL_UNAVAILABLE"); }
        writing.join().map_err(|_| "REPORT_READER_FAILED")?.map_err(|_| "REPORT_READER_FAILED")?;
        Ok(data)
    })?;
    Ok(Reading { engine: "Tesseract (eng)", lines: parse_tsv(&data, image)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_boxes_form_lines_on_the_displayed_raster() {
        let header = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n";
        let words = "5\t1\t1\t1\t1\t1\t1\t2\t3\t4\t90\tSample\n5\t1\t1\t1\t1\t2\t5\t2\t4\t4\t91\t729\n";
        let image = Raster { width: 10, height: 10, pixels: &[255; 100] };
        let lines = parse_tsv(format!("{header}{words}").as_bytes(), &image).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Sample 729");
        assert_eq!(lines[0].bounds, [1000,2000,9000,6000]);
        let outside = words.replace("\t5\t2\t4\t4", "\t9\t2\t4\t4");
        assert!(parse_tsv(format!("{header}{outside}").as_bytes(), &image).is_err());
    }
}
