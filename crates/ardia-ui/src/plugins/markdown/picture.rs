use super::{Block, ESCAPABLE, markdown_link, parse_blocks};

const MAX_SIDE: u32 = 100_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub alt: String,
    pub url: String,
    pub size: Option<(u32, u32)>,
}

fn closing_bracket(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            ']' => return Some(at),
            _ => {}
        }
    }
    None
}

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == '\\' && ESCAPABLE.contains(*next) => {
                out.push(*next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

fn size(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.strip_prefix('=')?.split_once('x')?;
    let side = |raw: &str| {
        raw.parse::<u32>()
            .ok()
            .filter(|side| (1..=MAX_SIDE).contains(side))
    };
    Some((side(width)?, side(height)?))
}

pub(super) fn picture(line: &str) -> Option<Picture> {
    let rest = line.trim().strip_prefix("![")?;
    let close = closing_bracket(rest)?;
    let inside = rest[close + 1..].strip_prefix('(')?.strip_suffix(')')?;
    let (url, size) = match inside.split_once(' ') {
        Some((url, tail)) => (url, Some(size(tail.trim())?)),
        None => (inside, None),
    };
    if url.contains(['(', ')', '<', '>', '"']) {
        return None;
    }
    Some(Picture {
        alt: plain(&rest[..close]),
        url: markdown_link(url)?,
        size,
    })
}

pub fn parse_article(source: &str) -> Vec<Block> {
    parse_blocks(source, 0, true)
}

#[cfg(test)]
mod tests {
    use super::super::parse_markdown;
    use super::*;

    #[test]
    fn a_line_that_is_only_a_picture_is_one() {
        assert_eq!(
            picture("![A \\[b\\]](https://i.example/a.jpg =800x600)"),
            Some(Picture {
                alt: "A [b]".into(),
                url: "https://i.example/a.jpg".into(),
                size: Some((800, 600)),
            })
        );
        assert_eq!(
            picture("![](https://i.example/a.jpg)").map(|p| (p.alt, p.size)),
            Some((String::new(), None))
        );
        for line in [
            "text ![a](https://i.example/a.jpg)",
            "![a](https://i.example/a.jpg) text",
            "![a](file:///etc/passwd)",
            "![a](data:image/png;base64,AAAA)",
            "![a](https://user@i.example/a.jpg)",
            "![a](https://i.example/a.jpg =0x4)",
            "![a](https://i.example/a.jpg =4x100001)",
            "![a](https://i.example/a.jpg \"title\")",
            "![a](https://i.example/a.jpg)(b)",
            "\\![a](https://i.example/a.jpg)",
            "![a\\](https://i.example/a.jpg)",
        ] {
            assert_eq!(picture(line), None, "{line}");
        }
    }

    #[test]
    fn pictures_are_blocks_only_where_they_are_asked_for() {
        let source = "One\n\n![a](https://i.example/a.jpg)\n\n> ![b](https://i.example/b.jpg)";
        let blocks = parse_article(source);
        assert!(matches!(&blocks[1], Block::Picture(found) if found.alt == "a"));
        assert!(
            matches!(&blocks[2], Block::Quote(inner) if matches!(&inner[0], Block::Picture(_)))
        );
        assert!(
            parse_markdown(source)
                .iter()
                .all(|block| !matches!(block, Block::Picture(_)))
        );
    }
}
