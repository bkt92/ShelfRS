use shelf_core::escape::escape_xml;

pub struct OpfMetadata<'a> {
    pub uuid: &'a str,
    pub title: &'a str,
    pub title_sort: &'a str,
    pub authors: &'a [String],
    pub tags: &'a [String],
    pub series: Option<&'a str>,
    pub series_index: f64,
    pub publisher: Option<&'a str>,
    pub languages: &'a [String],
    pub description: Option<&'a str>,
    pub pubdate: &'a str,
    pub rating: Option<i64>,
}

/// Generate a Calibre-compatible `metadata.opf` XML file.
/// Mirrors `cps/tasks/metadata_backup.py`.
pub fn generate_opf_xml(m: &OpfMetadata<'_>) -> String {
    let mut xml = format!(
        r#"<?xml version='1.0' encoding='utf-8'?>
<package xmlns="http://www.idpf.org/2007/opf" unique-identifier="uuid_id" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:identifier opf:scheme="uuid" id="uuid_id">{}</dc:identifier>
    <dc:title>{}</dc:title>
    <meta name="calibre:title_sort" content="{}"/>
"#,
        escape_xml(m.uuid),
        escape_xml(m.title),
        escape_xml(m.title_sort),
    );
    for a in m.authors {
        xml.push_str(&format!(
            "    <dc:creator opf:role=\"aut\">{}</dc:creator>\n",
            escape_xml(a)
        ));
    }
    if let Some(d) = m.description {
        if !d.trim().is_empty() {
            xml.push_str(&format!("    <dc:description>{}</dc:description>\n", escape_xml(d)));
        }
    }
    if let Some(p) = m.publisher {
        if !p.trim().is_empty() {
            xml.push_str(&format!("    <dc:publisher>{}</dc:publisher>\n", escape_xml(p)));
        }
    }
    if !m.pubdate.trim().is_empty() {
        xml.push_str(&format!("    <dc:date>{}</dc:date>\n", escape_xml(m.pubdate)));
    }
    for l in m.languages {
        xml.push_str(&format!("    <dc:language>{}</dc:language>\n", escape_xml(l)));
    }
    for t in m.tags {
        xml.push_str(&format!("    <dc:subject>{}</dc:subject>\n", escape_xml(t)));
    }
    if let Some(s) = m.series {
        if !s.trim().is_empty() {
            xml.push_str(&format!(
                "    <meta name=\"calibre:series\" content=\"{}\"/>\n    <meta name=\"calibre:series_index\" content=\"{}\"/>\n",
                escape_xml(s),
                m.series_index
            ));
        }
    }
    if let Some(r) = m.rating {
        xml.push_str(&format!("    <meta name=\"calibre:rating\" content=\"{r}\"/>\n"));
    }
    xml.push_str("  </metadata>\n  <guide>\n    <reference type=\"cover\" title=\"Cover\" href=\"cover.jpg\"/>\n  </guide>\n</package>\n");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_opf_xml() {
        let authors = vec!["Frank Herbert".to_string()];
        let tags = vec!["Sci-Fi".to_string()];
        let langs = vec!["eng".to_string()];
        let opf = generate_opf_xml(&OpfMetadata {
            uuid: "u-1",
            title: "Dune",
            title_sort: "Dune",
            authors: &authors,
            tags: &tags,
            series: Some("Dune"),
            series_index: 1.0,
            publisher: Some("Chilton"),
            languages: &langs,
            description: Some("Desert planet"),
            pubdate: "1965-08-01",
            rating: Some(10),
        });
        assert!(opf.contains("<dc:title>Dune</dc:title>"));
        assert!(opf.contains("calibre:series"));
        assert!(opf.contains("calibre:rating"));
    }
}
