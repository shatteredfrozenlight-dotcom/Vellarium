//! Every format Vellarium can share in writes the sample document, and the editable ones read back
//! with its text.

use wordcraft_engine::io::{open_bytes, save_bytes};

fn first_text(doc: &wordcraft_doc::Document) -> String {
    doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).find(|t| t.len() > 8).unwrap_or_default()
}

#[test]
fn every_share_format_writes_the_document() {
    let doc = wordcraft_engine::sample::sample_document();
    let text = first_text(&doc);
    assert!(!text.is_empty());
    let mut report = vec![];
    for ext in ["docx", "odt", "fodt", "ott", "rtf", "pdf", "html", "md", "txt", "tex", "dotx", "docm"] {
        let name = format!("Share.{ext}");
        let bytes = save_bytes(&name, &doc).unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert!(bytes.len() > 100, "{ext}: only {} bytes", bytes.len());
        let reads_back = match open_bytes(&name, &bytes) {
            Ok(back) => first_text(&back) == text,
            Err(_) => false,
        };
        report.push(format!("{ext}: {} bytes, reopens with its text: {reads_back}", bytes.len()));
        if matches!(ext, "docx" | "odt" | "fodt" | "rtf" | "html" | "md" | "txt") {
            assert!(reads_back, "{ext} didn't read back: {report:#?}");
        }
    }
    println!("{}", report.join("\n"));
}
