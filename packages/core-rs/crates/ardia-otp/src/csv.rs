use zeroize::Zeroizing;

use crate::Error;

pub const MOST_ROWS: usize = 100_000;
pub type Row = Vec<Zeroizing<String>>;

pub fn read(text: &str) -> Result<Vec<Row>, Error> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let separator = {
        let head = text.lines().next().unwrap_or_default();
        [',', ';', '\t']
            .into_iter()
            .max_by_key(|c| (head.matches(*c).count(), *c == ','))
            .unwrap_or(',')
    };
    let mut rows = Vec::new();
    let mut row: Row = Vec::new();
    let mut cell = Zeroizing::new(String::new());
    let mut quoted = false;
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => {
                quoted = true;
                started = true;
            }
            c if c == separator => {
                row.push(std::mem::take(&mut cell));
                started = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                if started || !cell.is_empty() {
                    row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut row));
                    if rows.len() > MOST_ROWS {
                        return Err(Error::TooLarge);
                    }
                }
                started = false;
            }
            c => cell.push(c),
        }
    }
    if quoted {
        return Err(Error::Format);
    }
    if started || !cell.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

pub fn write_cell(out: &mut String, text: &str) {
    if text.contains([',', '"', '\n', '\r', ';']) {
        out.push('"');
        for c in text.chars() {
            if c == '"' {
                out.push('"');
            }
            out.push(c);
        }
        out.push('"');
    } else {
        out.push_str(text);
    }
}
