//! Tests for the .pptx reader (T-069), on a small deck written here.

use std::io::{Cursor, Write};

use super::slides::*;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn rels(items: &[(&str, &str)]) -> String {
    let body: String = items
        .iter()
        .map(|(id, t)| format!(r#"<Relationship Id="{id}" Type="x" Target="{t}"/>"#))
        .collect();
    format!(
        r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}<Relationship Id="ext" Type="x" Target="https://example.com" TargetMode="External"/></Relationships>"#
    )
}

fn deck() -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut put = |name: &str, body: &[u8]| {
            z.start_file(name, opt).unwrap();
            z.write_all(body).unwrap();
        };
        put("ppt/presentation.xml", format!(r#"<p:presentation {NS}><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#).as_bytes());
        put(
            "ppt/_rels/presentation.xml.rels",
            rels(&[
                ("rId1", "theme/theme1.xml"),
                ("rId2", "slides/slide1.xml"),
                ("rId3", "slides/slide2.xml"),
            ])
            .as_bytes(),
        );
        put("ppt/theme/theme1.xml", format!(r#"<a:theme {NS}><a:themeElements><a:clrScheme name="x"><a:dk1><a:sysClr val="windowText" lastClr="111111"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="3B9EFF"/></a:accent1></a:clrScheme></a:themeElements></a:theme>"#).as_bytes());
        put("ppt/slideLayouts/slideLayout1.xml", format!(r#"<p:sldLayout {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="0B0B0C"/></a:solidFill></p:bgPr></p:bg><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="3000" cy="400"/></a:xfrm></p:spPr></p:sp></p:spTree></p:cSld></p:sldLayout>"#).as_bytes());
        put(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            rels(&[]).as_bytes(),
        );
        put("ppt/slides/slide1.xml", format!(r#"<p:sld {NS}><p:cSld><p:spTree>
            <p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr anchor="b"/><a:p><a:r><a:rPr sz="4400" b="1"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:rPr><a:t>Token refresh &amp; retries</a:t></a:r></a:p></p:txBody></p:sp>
            <p:sp><p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm></p:spPr><p:txBody><a:p><a:pPr lvl="1"><a:buChar char="•"/></a:pPr><a:r><a:t>One refresh at a time</a:t></a:r><a:br/><a:r><a:rPr i="1"/><a:t>shared</a:t></a:r></a:p></p:txBody></p:sp>
            <p:pic><p:blipFill><a:blip r:embed="rId5"/></p:blipFill><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr></p:pic>
            <p:grpSp><p:grpSpPr><a:xfrm><a:off x="1000" y="1000"/><a:ext cx="200" cy="200"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm></p:grpSpPr>
              <p:sp><p:spPr><a:xfrm><a:off x="50" y="50"/><a:ext cx="10" cy="10"/></a:xfrm><a:solidFill><a:srgbClr val="ff0000"/></a:solidFill></p:spPr></p:sp></p:grpSp>
            <p:graphicFrame><p:xfrm><a:off x="5" y="6"/><a:ext cx="7" cy="8"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tr><a:tc><a:txBody><a:p><a:r><a:t>Attempt</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>Wait</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>
            <p:graphicFrame><p:xfrm><a:off x="5" y="6"/><a:ext cx="7" cy="8"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"/></a:graphic></p:graphicFrame>
            </p:spTree></p:cSld></p:sld>"#).as_bytes());
        put(
            "ppt/slides/_rels/slide1.xml.rels",
            rels(&[
                ("rId1", "../slideLayouts/slideLayout1.xml"),
                ("rId5", "../media/image1.png"),
                ("rId9", "../notesSlides/notesSlide1.xml"),
            ])
            .as_bytes(),
        );
        put("ppt/notesSlides/notesSlide1.xml", format!(r#"<p:notes {NS}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Mention the incident.</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#).as_bytes());
        put("ppt/slides/slide2.xml", format!(r#"<p:sld {NS} show="0"><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></p:bgPr></p:bg><p:spTree/></p:cSld></p:sld>"#).as_bytes());
        put("ppt/media/image1.png", b"\x89PNG fake");
        put("docProps/app.xml", b"<x/>");
        z.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn a_deck_reads_into_slides_with_shapes_and_notes() {
    let bytes = deck();
    let d = read_deck(Cursor::new(&bytes), bytes.len() as u64).unwrap();
    assert_eq!((d.width, d.height), (12_192_000, 6_858_000));
    assert_eq!(d.text_color, "#111111");
    assert_eq!(d.slides.len(), 2);
    let s = &d.slides[0];
    assert_eq!(s.title, "Token refresh & retries");
    assert_eq!(s.notes, "Mention the incident.");
    // The slide has no background of its own: the layout's is used.
    assert_eq!(s.background.as_deref(), Some("#0b0b0c"));
    match &s.shapes[0] {
        Shape::Text {
            frame,
            paragraphs,
            anchor,
            placeholder,
            ..
        } => {
            // The title placeholder has no frame of its own: the layout's is used.
            assert_eq!(
                *frame,
                Frame {
                    x: 100,
                    y: 200,
                    w: 3000,
                    h: 400
                }
            );
            assert_eq!(anchor.as_deref(), Some("b"));
            assert_eq!(placeholder.as_deref(), Some("title"));
            let r = &paragraphs[0].runs[0];
            assert_eq!(r.size, Some(44.0));
            assert!(r.bold);
            assert_eq!(r.color.as_deref(), Some("#3b9eff"));
        }
        other => panic!("{other:?}"),
    }
    match &s.shapes[1] {
        Shape::Text { paragraphs, .. } => {
            assert_eq!(paragraphs[0].level, 1);
            assert!(paragraphs[0].bullet);
            let texts: Vec<_> = paragraphs[0].runs.iter().map(|r| r.text.as_str()).collect();
            assert_eq!(texts, ["One refresh at a time", "\n", "shared"]);
            assert!(paragraphs[0].runs[2].italic);
        }
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(&s.shapes[2], Shape::Picture { media, .. } if media == "ppt/media/image1.png")
    );
    // A shape inside a group (child space 100 → 200 EMU at 1000,1000) lands at 1100,1100.
    match &s.shapes[3] {
        Shape::Text { frame, fill, .. } => {
            assert_eq!(
                *frame,
                Frame {
                    x: 1100,
                    y: 1100,
                    w: 20,
                    h: 20
                }
            );
            assert_eq!(fill.as_deref(), Some("#ff0000"));
        }
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(&s.shapes[4], Shape::Table { rows, .. } if rows == &vec![vec!["Attempt".to_string(), "Wait".to_string()]])
    );
    assert!(matches!(&s.shapes[5], Shape::Other { label, .. } if label == "Chart"));
    let hidden = &d.slides[1];
    assert!(hidden.hidden);
    assert_eq!(hidden.background.as_deref(), Some("#ffffff"));
}

#[test]
fn only_the_decks_own_pictures_can_be_read() {
    let bytes = deck();
    assert_eq!(
        read_media(Cursor::new(&bytes), "ppt/media/image1.png").unwrap(),
        b"\x89PNG fake"
    );
    for bad in [
        "docProps/app.xml",
        "ppt/media/../presentation.xml",
        "ppt/media/none.png",
    ] {
        assert!(read_media(Cursor::new(&bytes), bad).is_err(), "{bad}");
    }
}

#[test]
fn not_a_deck_says_so() {
    assert!(
        read_deck(Cursor::new(b"plain text".to_vec()), 10)
            .unwrap_err()
            .contains("PowerPoint")
    );
}

#[test]
fn relative_targets_resolve_against_the_part() {
    assert_eq!(join_part("ppt/slides", "../media/a.png"), "ppt/media/a.png");
    assert_eq!(
        join_part("ppt", "slides/slide1.xml"),
        "ppt/slides/slide1.xml"
    );
    assert_eq!(
        join_part("ppt/slides", "/ppt/media/b.png"),
        "ppt/media/b.png"
    );
}

#[test]
fn deep_or_huge_xml_is_refused_instead_of_overflowing_the_stack() {
    let nested = |depth: usize| format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    // Real slides nest a few dozen levels; that still parses.
    let ok = parse_xml(&nested(MAX_DEPTH)).unwrap();
    assert_eq!(ok.find("a").map(|n| n.name.as_str()), Some("a"));
    // A hostile part nested far deeper is refused (it would otherwise overflow the stack
    // in `find` and in the tree's drop).
    let err = parse_xml(&nested(200_000)).unwrap_err();
    assert!(err.contains("nested too deeply"), "{err}");
    let flat = format!("<r>{}</r>", "<a/>".repeat(MAX_NODES + 1));
    assert!(parse_xml(&flat).unwrap_err().contains("too many elements"));
}
