//! Pure-Rust document generation for the agent: Markdown, HTML, PDF, DOCX, XLSX, PPTX.
use serde_json::Value;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if (c.is_alphanumeric() || c == ' ') && !c.is_ascii() {
            // keep basic latin transliteration fallback: skip accents by using lowercase alnum ascii only
            if let Some(ch) = deaccent(c) {
                out.push(ch);
            }
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "document".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

fn deaccent(c: char) -> Option<char> {
    Some(match c.to_ascii_lowercase() {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ÿ' => 'y',
        _ => return None,
    })
}

// ---------------------------------------------------------------- plain text / HTML

pub fn markdown_document(title: &str, content: &str) -> String {
    let trimmed = content.trim();
    if trimmed.starts_with("# ") || trimmed.starts_with("#\n") {
        content.to_string()
    } else {
        format!("# {}\n\n{}\n", title.trim(), content.trim())
    }
}

pub fn html_document(title: &str, content: &str) -> String {
    let mut body = String::new();
    for line in content.lines() {
        let l = line.trim_end();
        if let Some(h) = l.strip_prefix("### ") {
            body.push_str(&format!("<h3>{}</h3>\n", html_escape(h)));
        } else if let Some(h) = l.strip_prefix("## ") {
            body.push_str(&format!("<h2>{}</h2>\n", html_escape(h)));
        } else if let Some(h) = l.strip_prefix("# ") {
            body.push_str(&format!("<h1>{}</h1>\n", html_escape(h)));
        } else if let Some(li) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            body.push_str(&format!("<li>{}</li>\n", html_escape(li)));
        } else if l.is_empty() {
            body.push_str("<p></p>\n");
        } else {
            body.push_str(&format!("<p>{}</p>\n", html_escape(l)));
        }
    }
    format!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>body{{font-family:system-ui,sans-serif;max-width:820px;margin:2rem auto;padding:0 1.5rem;line-height:1.55;color:#1d1d1f}}h1,h2,h3{{line-height:1.25}}li{{margin:.25rem 0}}</style>\n</head>\n<body>\n<h1>{}</h1>\n{}\n</body>\n</html>\n",
        html_escape(title),
        html_escape(title),
        body
    )
}

// ---------------------------------------------------------------- PDF

fn pdf_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 32 || (c as u32) > 126 => {
                // Helvetica WinAnsi: approximate common accents
                let mapped = match c {
                    'é' | 'è' | 'ê' | 'ë' => Some("e"),
                    'à' | 'â' | 'ä' => Some("a"),
                    'î' | 'ï' => Some("i"),
                    'ô' | 'ö' => Some("o"),
                    'ù' | 'û' | 'ü' => Some("u"),
                    'ç' => Some("c"),
                    'É' => Some("E"),
                    '’' => Some("'"),
                    '«' | '»' => Some("\""),
                    '…' => Some("..."),
                    '—' | '–' => Some("-"),
                    '\t' => Some("    "),
                    _ => None,
                };
                match mapped {
                    Some(m) => out.push_str(m),
                    None => out.push(' '),
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn wrap_pdf_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim_end();
        if raw.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in raw.split_whitespace() {
            if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > max_chars
            {
                lines.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub fn pdf_document(title: &str, content: &str) -> Vec<u8> {
    let full = format!("{}\n\n{}", title.trim(), content.trim());
    let lines = wrap_pdf_lines(&full, 88);
    let per_page = 46usize;
    let pages: Vec<Vec<String>> = lines.chunks(per_page).map(|c| c.to_vec()).collect();
    let pages = if pages.is_empty() {
        vec![vec![String::new()]]
    } else {
        pages
    };
    let n = pages.len();
    let mut objects: Vec<String> = Vec::new();
    // 1 catalog, 2 pages, 3 font
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + i)).collect();
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        n
    ));
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    );
    let mut contents: Vec<String> = Vec::new();
    for lines in &pages {
        let mut stream = String::from("BT\n/F1 11 Tf\n50 792 Td\n16 TL\n");
        for line in lines {
            stream.push_str(&format!("({}) Tj\nT*\n", pdf_escape(line)));
        }
        stream.push_str("ET");
        contents.push(stream);
    }
    for i in 0..n {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 4 + n + i));
    }
    for stream in &contents {
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            stream.len(),
            stream
        ));
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, obj).as_bytes());
    }
    let xref_pos = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref_pos
        )
        .as_bytes(),
    );
    out
}

// ---------------------------------------------------------------- OOXML helpers

fn zip_file(w: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, content: &str) {
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let _ = w.start_file(name, opts);
    let _ = w.write_all(content.as_bytes());
}

fn finish_zip(w: ZipWriter<Cursor<Vec<u8>>>) -> Vec<u8> {
    match w.finish() {
        Ok(c) => c.into_inner(),
        Err(_) => Vec::new(),
    }
}

// ---------------------------------------------------------------- DOCX

pub fn docx_document(title: &str, content: &str) -> Vec<u8> {
    let mut paras = String::new();
    let title_para = format!(
        "<w:p><w:pPr><w:spacing w:after=\"240\"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val=\"36\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        xml_escape(title.trim())
    );
    paras.push_str(&title_para);
    for line in content.lines() {
        let l = line.trim_end();
        if l.is_empty() {
            paras.push_str("<w:p/>");
            continue;
        }
        let (style, text): (&str, String) = if let Some(h) = l.strip_prefix("# ") {
            ("<w:rPr><w:b/><w:sz w:val=\"28\"/></w:rPr>", h.to_string())
        } else if let Some(h) = l.strip_prefix("## ") {
            ("<w:rPr><w:b/><w:sz w:val=\"24\"/></w:rPr>", h.to_string())
        } else if let Some(li) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            ("", format!("• {li}"))
        } else {
            ("", l.to_string())
        };
        paras.push_str(&format!(
            "<w:p><w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            style,
            xml_escape(&text)
        ));
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\"/></w:sectPr></w:body></w:document>",
        paras
    );
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    zip_file(&mut w, "[Content_Types].xml", content_types);
    zip_file(&mut w, "_rels/.rels", rels);
    zip_file(&mut w, "word/document.xml", &document);
    finish_zip(w)
}

// ---------------------------------------------------------------- XLSX

pub fn xlsx_document(content: &str, rows: Option<&Value>) -> Vec<u8> {
    let mut table: Vec<Vec<String>> = Vec::new();
    if let Some(Value::Array(arr)) = rows {
        for row in arr {
            match row {
                Value::Array(cells) => table.push(
                    cells
                        .iter()
                        .map(|c| {
                            c.as_str()
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| c.to_string())
                        })
                        .collect(),
                ),
                other => table.push(vec![other
                    .as_str()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| other.to_string())]),
            }
        }
    } else {
        for line in content.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let cells: Vec<String> = if line.contains('\t') {
                line.split('\t').map(|s| s.trim().to_string()).collect()
            } else if line.contains('|') {
                line.trim_matches('|')
                    .split('|')
                    .map(|s| s.trim().to_string())
                    .collect()
            } else if line.contains(';') {
                line.split(';').map(|s| s.trim().to_string()).collect()
            } else {
                line.split(',').map(|s| s.trim().to_string()).collect()
            };
            table.push(cells);
        }
    }
    if table.is_empty() {
        table.push(vec!["".into()]);
    }
    let col_name = |mut idx: usize| -> String {
        let mut name = String::new();
        idx += 1;
        while idx > 0 {
            let rem = (idx - 1) % 26;
            name.insert(0, (b'A' + rem as u8) as char);
            idx = (idx - 1) / 26;
        }
        name
    };
    let mut sheet = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>");
    for (r, row) in table.iter().enumerate() {
        sheet.push_str(&format!("<row r=\"{}\">", r + 1));
        for (c, cell) in row.iter().enumerate() {
            sheet.push_str(&format!(
                "<c r=\"{}{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                col_name(c),
                r + 1,
                xml_escape(cell)
            ));
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Feuille1" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    zip_file(&mut w, "[Content_Types].xml", content_types);
    zip_file(&mut w, "_rels/.rels", rels);
    zip_file(&mut w, "xl/workbook.xml", workbook);
    zip_file(&mut w, "xl/_rels/workbook.xml.rels", workbook_rels);
    zip_file(&mut w, "xl/worksheets/sheet1.xml", &sheet);
    finish_zip(w)
}

// ---------------------------------------------------------------- PPTX

const PPT_NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

fn ppt_text_shape(
    id: u32,
    name: &str,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    paragraphs: &[String],
    size: u32,
    bold: bool,
) -> String {
    let mut ps = String::new();
    for line in paragraphs {
        ps.push_str(&format!(
            "<a:p><a:r><a:rPr lang=\"fr-FR\" sz=\"{}\"{} dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>",
            size * 100,
            if bold { " b=\"1\"" } else { "" },
            xml_escape(line)
        ));
    }
    if paragraphs.is_empty() {
        ps.push_str("<a:p><a:r><a:t></a:t></a:r></a:p>");
    }
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\"/><a:lstStyle/>{ps}</p:txBody></p:sp>"
    )
}

fn ppt_slide(shapes: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sld {PPT_NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
    )
}

pub fn pptx_document(title: &str, content: &str) -> Vec<u8> {
    // Build slides: title slide + content slides (8 lines each).
    let mut slides: Vec<String> = Vec::new();
    let title_shape = ppt_text_shape(
        2,
        "Title",
        457200,
        1828800,
        8229600,
        1371600,
        &[title.trim().to_string()],
        36,
        true,
    );
    let sub_shape = ppt_text_shape(
        3,
        "Subtitle",
        457200,
        3200400,
        8229600,
        685800,
        &["Généré par Wroom".to_string()],
        16,
        false,
    );
    slides.push(ppt_slide(&format!("{title_shape}{sub_shape}")));
    let lines: Vec<String> = content
        .lines()
        .map(|l| l.trim_end().trim_start_matches('#').trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let chunks: Vec<Vec<String>> = if lines.is_empty() {
        vec![vec!["".into()]]
    } else {
        lines.chunks(8).map(|c| c.to_vec()).collect()
    };
    for chunk in chunks {
        let body = ppt_text_shape(
            2, "Body", 457200, 685800, 8229600, 5029200, &chunk, 18, false,
        );
        slides.push(ppt_slide(&body));
    }
    let n = slides.len();
    let mut ct = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/><Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/><Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/>");
    for i in 1..=n {
        ct.push_str(&format!("<Override PartName=\"/ppt/slides/slide{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"));
    }
    ct.push_str("</Types>");
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#;
    let mut pres_rels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>");
    let mut sld_ids = String::new();
    for i in 1..=n {
        pres_rels.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{i}.xml\"/>", i + 1));
        sld_ids.push_str(&format!(
            "<p:sldId id=\"{}\" r:id=\"rId{}\"/>",
            255 + i,
            i + 1
        ));
    }
    pres_rels.push_str("</Relationships>");
    let presentation = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:presentation {PPT_NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{sld_ids}</p:sldIdLst><p:sldSz cx=\"9144000\" cy=\"6858000\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>"
    );
    let master = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sldMaster {PPT_NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst></p:sldMaster>"
    );
    let master_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#;
    let layout = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:sldLayout {PPT_NS} type=\"blank\"><p:cSld name=\"Blank\"><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"
    );
    let layout_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#;
    let slide_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#;
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    zip_file(&mut w, "[Content_Types].xml", &ct);
    zip_file(&mut w, "_rels/.rels", rels);
    zip_file(&mut w, "ppt/presentation.xml", &presentation);
    zip_file(&mut w, "ppt/_rels/presentation.xml.rels", &pres_rels);
    zip_file(&mut w, "ppt/slideMasters/slideMaster1.xml", &master);
    zip_file(
        &mut w,
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        master_rels,
    );
    zip_file(&mut w, "ppt/slideLayouts/slideLayout1.xml", &layout);
    zip_file(
        &mut w,
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        layout_rels,
    );
    for (i, slide) in slides.iter().enumerate() {
        zip_file(&mut w, &format!("ppt/slides/slide{}.xml", i + 1), slide);
        zip_file(
            &mut w,
            &format!("ppt/slides/_rels/slide{}.xml.rels", i + 1),
            slide_rels,
        );
    }
    finish_zip(w)
}

// ---------------------------------------------------------------- entry point

pub fn generate(
    format: &str,
    title: &str,
    content: &str,
    rows: Option<&Value>,
) -> Result<(String, Vec<u8>), String> {
    let fmt = format.trim().to_lowercase();
    let title = if title.trim().is_empty() {
        "Document"
    } else {
        title.trim()
    };
    let slug = slugify(title);
    match fmt.as_str() {
        "md" | "markdown" => Ok((format!("{slug}.md"), markdown_document(title, content).into_bytes())),
        "html" => Ok((format!("{slug}.html"), html_document(title, content).into_bytes())),
        "pdf" => Ok((format!("{slug}.pdf"), pdf_document(title, content))),
        "docx" => Ok((format!("{slug}.docx"), docx_document(title, content))),
        "xlsx" | "xls" => Ok((format!("{slug}.xlsx"), xlsx_document(content, rows))),
        "pptx" | "ppt" => Ok((format!("{slug}.pptx"), pptx_document(title, content))),
        "txt" | "text" => Ok((format!("{slug}.txt"), format!("{title}\n\n{content}\n").into_bytes())),
        other => Err(format!("Format non pris en charge : {other} (utilisez md, html, pdf, docx, xlsx, pptx ou txt).")),
    }
}

pub fn save_document(
    dir: &std::path::Path,
    format: &str,
    title: &str,
    content: &str,
    rows: Option<&Value>,
) -> Result<std::path::PathBuf, String> {
    let (filename, bytes) = generate(format, title, content, rows)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Dossier documents : {e}"))?;
    let path = dir.join(&filename);
    std::fs::write(&path, bytes).map_err(|e| format!("Écriture du document : {e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_all_document_formats() {
        let rows = serde_json::json!([["Nom", "Valeur"], ["Alpha", "42"]]);
        for fmt in ["md", "html", "pdf", "docx", "xlsx", "pptx", "txt"] {
            let (name, bytes) = generate(
                fmt,
                "Rapport été 2026",
                "# Titre\n\n- point un\n- point deux",
                Some(&rows),
            )
            .unwrap();
            assert!(bytes.len() > 20, "{fmt}");
            assert!(!name.is_empty());
            if fmt == "pdf" {
                assert!(bytes.starts_with(b"%PDF-1.4"));
            }
            if matches!(fmt, "docx" | "xlsx" | "pptx") {
                let reader = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
                assert!(reader.len() >= 3, "{fmt}");
            }
        }
        assert!(generate("exe", "x", "y", None).is_err());
    }

    #[test]
    fn html_escapes_markup() {
        let html = html_document("Test", "<script>alert(1)</script>");
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;"));
    }
}
