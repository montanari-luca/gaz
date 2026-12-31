use ardia_ui::plugins::markdown::{Block, Span, parse_markdown};
use serde_json::{Value, json};

use super::*;
use crate::reader::ARTICLE as SCRIPT;

const PAGE: &str = include_str!("fixtures/article_page.js");
const STORY: &str = "https://reads.example/story?a=1";

fn run(mut page: Value) -> Value {
    page["url"] = json!(STORY);
    let output = std::process::Command::new("node")
        .arg("-e")
        .arg(PAGE.replace("ARTICLE_SCRIPT", &format!("({SCRIPT})")))
        .arg(page.to_string())
        .output()
        .expect("node runs the article script");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("the script answers with JSON")
}

fn markdown(html: &str) -> String {
    let answer = run(json!({ "html": html, "title": "T" }));
    assert_eq!(answer["article"], true);
    answer["markdown"].as_str().unwrap().to_owned()
}

fn words(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

fn paragraph(html: &str) -> Vec<Span> {
    let blocks = parse_markdown(&markdown(html));
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    match blocks.into_iter().next() {
        Some(Block::Paragraph(spans)) => spans,
        other => panic!("{other:?}"),
    }
}

#[test]
fn page_text_comes_back_exactly_even_when_it_looks_like_markdown() {
    for text in [
        "*not bold* and _under_ and `tick` and [x](y) and \\ back",
        "# not a heading",
        "> not a quote",
        "- not a list",
        "+ not a list",
        "1999. A year",
        "7) seven",
        "--- not a rule",
        "~~~ not a fence",
        "![not a picture](https://a.b/c.png)",
        "snake_case__name and 2 * 3 * 4 ** 5",
    ] {
        let spans = paragraph(&format!("<p>{}</p>", text.replace('>', "&gt;")));
        assert_eq!(words(&spans).trim_start_matches('\u{200b}'), text);
        assert!(
            spans
                .iter()
                .all(|s| !s.bold && !s.italic && !s.code && s.url.is_none()),
            "{text}: {spans:?}"
        );
    }
}

#[test]
fn styles_keep_every_word_whatever_order_they_come_in() {
    let looks = [
        ("", ""),
        ("<b>", "</b>"),
        ("<i>", "</i>"),
        ("<b><i>", "</i></b>"),
        ("<code>", "</code>"),
        ("<a href=\"https://a.b/c_(d)?x=__\">", "</a>"),
        ("<a href=\"https://e.f/\"><b>", "</b></a>"),
    ];
    let texts = ["one", "t*o", "th_ee", "[4]", "fi`e", " six "];
    let mut pages = Vec::new();
    for (index, first) in looks.iter().enumerate() {
        for second in &looks {
            for third in &looks {
                let picked = [
                    texts[index % 6],
                    texts[(index + 1) % 6],
                    texts[(index + 3) % 6],
                ];
                let html: String = [first, second, third]
                    .iter()
                    .zip(picked)
                    .map(|((open, close), text)| format!("{open}{text}{close}"))
                    .collect();
                let said = picked.concat();
                pages.push((html, said.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
        }
    }
    let html: String = pages
        .iter()
        .map(|(html, _)| format!("<p>{html}</p>"))
        .collect();
    let blocks = parse_markdown(&markdown(&html));
    assert_eq!(blocks.len(), pages.len());
    for (block, (html, said)) in blocks.iter().zip(&pages) {
        let Block::Paragraph(spans) = block else {
            panic!("{html}: {block:?}");
        };
        assert_eq!(&words(spans), said, "{html}");
    }
}

#[test]
fn bold_italic_code_and_links_survive() {
    let spans = paragraph(
        "<p>A <strong>b</strong> <em>c</em> <code>d()</code> <a href=\"/e(1)\">e</a> <b><i>f</i></b></p>",
    );
    assert_eq!(words(&spans), "A b c d() e f");
    assert!(spans.iter().any(|s| s.text == "b" && s.bold));
    assert!(spans.iter().any(|s| s.text == "c" && s.italic));
    assert!(spans.iter().any(|s| s.text == "d()" && s.code));
    assert!(spans.iter().any(|s| s.text == "f" && s.bold && s.italic));
    assert!(
        spans
            .iter()
            .any(|s| s.url.as_deref() == Some("https://reads.example/e%281%29"))
    );
}

#[test]
fn only_web_links_to_other_pages_stay_links() {
    for href in [
        "javascript:alert(1)",
        "data:text/html,x",
        "file:///etc/passwd",
        "https://user:pass@a.b/",
        "#part",
        "https://reads.example/story?a=1#part",
    ] {
        let spans = paragraph(&format!("<p><a href=\"{href}\">go</a></p>"));
        assert_eq!(
            (words(&spans).as_str(), &spans[0].url),
            ("go", &None),
            "{href}"
        );
    }
}

#[test]
fn headings_lists_quotes_code_and_tables_keep_their_shape() {
    let blocks = parse_markdown(&markdown(
        "<h2>Two</h2><h4>Four #</h4><ol start=\"3\"><li>x<ul><li>y</li></ul></li><li><p>z</p></li></ol>\
         <blockquote><p>q</p><p>r</p></blockquote><pre><code>a\n  ```b\n</code></pre><hr>\
         <table><tr><th>K</th><th>V</th></tr><tr><td>1</td><td>2</td></tr></table>",
    ));
    let Block::Heading { level: 2, spans } = &blocks[0] else {
        panic!("{:?}", blocks[0]);
    };
    assert_eq!(words(spans), "Two");
    let Block::Heading { level: 3, spans } = &blocks[1] else {
        panic!("{:?}", blocks[1]);
    };
    assert_eq!(words(spans), "Four #");
    let Block::List {
        ordered: true,
        items,
    } = &blocks[2]
    else {
        panic!("{:?}", blocks[2]);
    };
    let seen: Vec<_> = items
        .iter()
        .map(|item| (item.marker.as_str(), item.depth, words(&item.spans)))
        .collect();
    assert_eq!(
        seen,
        [
            ("3.", 0, "x".into()),
            ("•", 1, "y".into()),
            ("4.", 0, "z".into())
        ]
    );
    assert!(matches!(&blocks[3], Block::Quote(inner) if inner.len() == 2));
    assert!(matches!(&blocks[4], Block::Code { text, .. } if text == "a\n  ```b"));
    assert_eq!(blocks[5], Block::Rule);
    assert!(
        matches!(&blocks[6], Block::Paragraph(spans) if words(spans) == "K · V" && spans[0].bold)
    );
    assert!(matches!(&blocks[7], Block::Paragraph(spans) if words(spans) == "1 · 2"));
}

#[test]
fn pictures_follow_their_text_with_a_size_and_small_ones_become_words() {
    let page = json!({
        "title": "T",
        "html": "<p>Before <img src=\"https://i.example/a.avif\" alt=\"A [b]\"> after <img src=\"https://i.example/s.png\" alt=\":)\" width=\"16\" height=\"16\"></p><img src=\"data:image/png;base64,AAAA\"><iframe src=\"https://www.youtube.com/embed/abcdefghijk?x=1\"></iframe>",
        "images": [{ "currentSrc": "https://i.example/a.avif", "src": "https://i.example/a.jpg", "naturalWidth": 800, "naturalHeight": 600 }],
    });
    assert_eq!(
        run(page)["markdown"],
        "Before after :)\n\n![A \\[b\\]](https://i.example/a.jpg =800x600)\n\n[▶ www.youtube.com](https://www.youtube.com/watch?v=abcdefghijk)"
    );
}

#[test]
fn a_page_with_no_article_gives_its_plain_text() {
    let answer =
        run(json!({ "pageTitle": " App  shell ", "text": "One *two*\n\n\n- three", "lang": "it" }));
    assert_eq!(answer["article"], false);
    assert_eq!(answer["title"], "App shell");
    assert_eq!(answer["markdown"], "One \\*two\\*\n\n\\- three");
    assert_eq!(answer["lang"], "it");
}

#[test]
fn a_long_page_stops_at_the_limit_between_blocks() {
    let html: String = (0..50).map(|n| format!("<p>paragraph {n} é</p>")).collect();
    let answer = run(json!({ "title": "T", "html": html, "limit": 100 }));
    let kept = answer["markdown"].as_str().unwrap();
    assert_eq!(answer["truncated"], true);
    assert!(kept.len() <= 100 && kept.ends_with('é'), "{kept}");
}

#[test]
fn an_answer_from_the_page_is_bounded_before_a_caller_sees_it() {
    let said = json!({
        "article": true, "title": "a\u{0}b".repeat(600), "byline": 4, "minutes": -2,
        "lang": "x".repeat(90), "dir": "up", "markdown": "ok", "extra": "dropped",
    });
    let read = |answer: &Value| read("t1", STORY, answer);
    let row = read(&Value::String(said.to_string())).unwrap();
    assert_eq!(
        row["title"].as_str().unwrap().chars().count(),
        MAX_TITLE_CHARS
    );
    assert!(!row["title"].as_str().unwrap().contains('\u{0}'));
    assert_eq!(
        (&row["byline"], &row["minutes"], &row["dir"]),
        (&json!(""), &json!(1), &json!("ltr"))
    );
    assert_eq!(row["lang"].as_str().unwrap().len(), MAX_LANG_CHARS);
    assert!(row.get("extra").is_none());
    let long = json!({ "markdown": "x".repeat(MAX_ARTICLE_BYTES + 1) }).to_string();
    assert!(read(&Value::String(long)).is_none());
    assert!(read(&said).is_none());
    assert!(read(&json!("[]")).is_none());
}
