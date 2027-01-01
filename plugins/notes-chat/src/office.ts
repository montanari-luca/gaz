type Zipped = { name: string; packed: number; size: number; method: number; at: number };
export type Archive = { names: string[]; text(name: string): string };

const MOST_ENTRIES = 5000;
const MOST_UNPACKED = 24_000_000;
const MOST_TEXT = 200_000;
const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const BROKEN = "The file is damaged.";

export function bytesOf(base64: string, most = Infinity): Uint8Array {
  const clean = base64.replace(/=+$/, "");
  const size = Math.min(Math.floor((clean.length * 3) / 4), most);
  const values = new Uint8Array(128);
  for (let at = 0; at < DIGITS.length; at++) values[DIGITS.charCodeAt(at)] = at;
  const out = new Uint8Array(size);
  for (let from = 0, to = 0; to < size; from += 4) {
    const four =
      (values[clean.charCodeAt(from) & 127] << 18) |
      (values[clean.charCodeAt(from + 1) & 127] << 12) |
      (values[(clean.charCodeAt(from + 2) || 65) & 127] << 6) |
      values[(clean.charCodeAt(from + 3) || 65) & 127];
    out[to++] = four >> 16;
    if (to < size) out[to++] = (four >> 8) & 255;
    if (to < size) out[to++] = four & 255;
  }
  return out;
}

export function utf8(bytes: Uint8Array): string {
  const parts: string[] = [];
  let units: number[] = [];
  for (let at = 0; at < bytes.length; ) {
    const first = bytes[at++];
    const more = first < 0x80 ? 0 : first < 0xc2 ? -1 : first < 0xe0 ? 1 : first < 0xf0 ? 2 : first < 0xf5 ? 3 : -1;
    let code = more < 0 ? 0xfffd : more === 0 ? first : first & (0x3f >> more);
    for (let left = more; left > 0; left--) {
      if ((bytes[at] & 0xc0) !== 0x80) {
        code = 0xfffd;
        break;
      }
      code = (code << 6) | (bytes[at++] & 0x3f);
    }
    if (code > 0xffff) units.push(0xd800 + ((code - 0x10000) >> 10), 0xdc00 + ((code - 0x10000) & 0x3ff));
    else units.push(code);
    if (units.length >= 4096) {
      parts.push(String.fromCharCode(...units));
      units = [];
    }
  }
  return parts.join("") + String.fromCharCode(...units);
}

type Codes = { counts: Uint16Array; symbols: Uint16Array };

function codesFor(lengths: number[]): Codes {
  const counts = new Uint16Array(16);
  for (const length of lengths) counts[length]++;
  counts[0] = 0;
  const starts = new Uint16Array(16);
  for (let at = 1; at < 16; at++) starts[at] = starts[at - 1] + counts[at - 1];
  const symbols = new Uint16Array(lengths.length);
  lengths.forEach((length, symbol) => {
    if (length > 0) symbols[starts[length]++] = symbol;
  });
  return { counts, symbols };
}

const LENGTHS = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_BITS = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const BACKS = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

export function inflate(from: Uint8Array, size: number): Uint8Array {
  const out = new Uint8Array(size);
  let to = 0;
  let at = 0;
  let held = 0;
  let count = 0;
  const bits = (wanted: number): number => {
    while (count < wanted) {
      if (at >= from.length) throw new Error(BROKEN);
      held |= from[at++] << count;
      count += 8;
    }
    const value = held & ((1 << wanted) - 1);
    held >>>= wanted;
    count -= wanted;
    return value;
  };
  const next = ({ counts, symbols }: Codes): number => {
    let code = 0;
    let first = 0;
    let index = 0;
    for (let length = 1; length < 16; length++) {
      code |= bits(1);
      const here = counts[length];
      if (code - here < first) return symbols[index + (code - first)];
      index += here;
      first = (first + here) << 1;
      code <<= 1;
    }
    throw new Error(BROKEN);
  };
  const fill = (length: number, value: number): number[] => new Array(length).fill(value);
  const fixed = codesFor([...fill(144, 8), ...fill(112, 9), ...fill(24, 7), ...fill(8, 8)]);
  const fixedBacks = codesFor(fill(30, 5));
  for (let last = 0; !last; ) {
    last = bits(1);
    const kind = bits(2);
    if (kind === 0) {
      held = 0;
      count = 0;
      const length = from[at] | (from[at + 1] << 8);
      at += 4;
      if (at + length > from.length || to + length > size) throw new Error(BROKEN);
      out.set(from.subarray(at, at + length), to);
      at += length;
      to += length;
      continue;
    }
    if (kind === 3) throw new Error(BROKEN);
    let codes = fixed;
    let backs = fixedBacks;
    if (kind === 2) {
      const many = bits(5) + 257;
      const far = bits(5) + 1;
      const short = bits(4) + 4;
      const sizes = fill(19, 0);
      for (let each = 0; each < short; each++) sizes[ORDER[each]] = bits(3);
      const packed = codesFor(sizes);
      const lengths: number[] = [];
      while (lengths.length < many + far) {
        const symbol = next(packed);
        if (symbol < 16) lengths.push(symbol);
        else if (symbol === 16) {
          if (lengths.length === 0) throw new Error(BROKEN);
          lengths.push(...fill(3 + bits(2), lengths[lengths.length - 1]));
        } else lengths.push(...fill(symbol === 17 ? 3 + bits(3) : 11 + bits(7), 0));
      }
      codes = codesFor(lengths.slice(0, many));
      backs = codesFor(lengths.slice(many, many + far));
    }
    for (;;) {
      const symbol = next(codes);
      if (symbol === 256) break;
      if (symbol < 256) {
        if (to >= size) throw new Error(BROKEN);
        out[to++] = symbol;
        continue;
      }
      if (symbol > 285) throw new Error(BROKEN);
      const length = LENGTHS[symbol - 257] + bits(LENGTH_BITS[symbol - 257]);
      const which = next(backs);
      if (which > 29) throw new Error(BROKEN);
      const back = BACKS[which] + bits(which < 4 ? 0 : (which >> 1) - 1);
      if (back > to || to + length > size) throw new Error(BROKEN);
      for (let end = to + length; to < end; to++) out[to] = out[to - back];
    }
  }
  return out.subarray(0, to);
}

export function unzip(bytes: Uint8Array): Archive {
  const two = (at: number) => bytes[at] | (bytes[at + 1] << 8);
  const four = (at: number) => (two(at) | (two(at + 2) << 16)) >>> 0;
  let end = bytes.length - 22;
  for (const stop = Math.max(0, end - 65_535); end >= stop && four(end) !== 0x06054b50; ) end--;
  if (end < 0 || four(end) !== 0x06054b50) throw new Error(BROKEN);
  const entries = new Map<string, Zipped>();
  let at = four(end + 16);
  for (let left = Math.min(two(end + 10), MOST_ENTRIES); left > 0; left--) {
    if (at + 46 > bytes.length || four(at) !== 0x02014b50) throw new Error(BROKEN);
    const named = two(at + 28);
    const name = utf8(bytes.subarray(at + 46, at + 46 + named));
    if (two(at + 8) & 1) throw new Error("The file is protected with a password.");
    entries.set(name, { name, method: two(at + 10), packed: four(at + 20), size: four(at + 24), at: four(at + 42) });
    at += 46 + named + two(at + 30) + two(at + 32);
  }
  let room = MOST_UNPACKED;
  const text = (name: string): string => {
    const entry = entries.get(name);
    if (!entry) return "";
    room -= entry.size;
    if (room < 0) throw new Error("The file holds too much to read.");
    if (four(entry.at) !== 0x04034b50) throw new Error(BROKEN);
    const start = entry.at + 30 + two(entry.at + 26) + two(entry.at + 28);
    const packed = bytes.subarray(start, start + entry.packed);
    if (packed.length !== entry.packed || ![0, 8].includes(entry.method)) throw new Error(BROKEN);
    return utf8(entry.method === 0 ? packed : inflate(packed, entry.size));
  };
  return { names: [...entries.keys()], text };
}

const ENTITIES: Record<string, string> = { lt: "<", gt: ">", amp: "&", quot: '"', apos: "'" };

export function plainXml(text: string): string {
  return text.replace(/&(?:#x([0-9a-f]{1,6})|#(\d{1,7})|(lt|gt|amp|quot|apos));/gi, (all, hex, number, name) => {
    if (name) return ENTITIES[name.toLowerCase()];
    const code = hex ? parseInt(hex, 16) : Number(number);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : all;
  });
}

const attribute = (tag: string, name: string): string =>
  plainXml(new RegExp(`\\s${name}="([^"]*)"`).exec(tag)?.[1] ?? "");

const numbered = (names: string[], shape: RegExp): string[] =>
  names
    .filter((name) => shape.test(name))
    .sort((a, b) => Number(shape.exec(a)?.[1]) - Number(shape.exec(b)?.[1]));

function flowing(xml: string, marks: RegExp, mark: (tag: string) => string): string {
  let out = "";
  for (const found of xml.matchAll(marks)) {
    out += found[1] !== undefined ? plainXml(found[1]) : mark(found[0]);
    if (out.length > MOST_TEXT) break;
  }
  return out.replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
}

const wordText = (archive: Archive): string =>
  flowing(
    archive.text("word/document.xml").replace(/<\/w:p>\s*<\/w:tc>/g, "</w:tc>").replace(/<\/w:tc>\s*<\/w:tr>/g, "</w:tr>"),
    /<w:t(?:\s[^>]*)?>([^<]*)<\/w:t>|<w:tab\/>|<w:br(?:\s[^>]*)?\/>|<\/w:p>|<\/w:tc>|<\/w:tr>/g,
    (tag) => (tag === "<w:tab/>" ? "\t" : tag === "</w:tc>" ? " | " : "\n"),
  );

function slidesText(archive: Archive): string {
  const out: string[] = [];
  let held = 0;
  numbered(archive.names, /^ppt\/slides\/slide(\d+)\.xml$/).every((name, at) => {
    const marks = /<a:t(?:\s[^>]*)?>([^<]*)<\/a:t>|<a:br(?:\s[^>]*)?\/>|<\/a:p>/g;
    const text = `Slide ${at + 1}\n${flowing(archive.text(name), marks, () => "\n")}`;
    out.push(text);
    held += text.length;
    return held < MOST_TEXT;
  });
  return out.join("\n\n");
}

const DAY = 86_400_000;
const isDateCode = (code: string): boolean => /[dmyhs]/i.test(code.replace(/"[^"]*"|\[[^\]]*\]|\\./g, ""));

function dateStyles(xml: string): boolean[] {
  const own = new Map<number, string>();
  for (const [tag] of xml.matchAll(/<numFmt\s[^>]*>/g)) own.set(Number(attribute(tag, "numFmtId")), attribute(tag, "formatCode"));
  const used = /<cellXfs[\s>][\s\S]*?<\/cellXfs>/.exec(xml)?.[0] ?? "";
  return [...used.matchAll(/<xf\s[^>]*>/g)].map(([tag]) => {
    const id = Number(attribute(tag, "numFmtId"));
    return (id >= 14 && id <= 22) || (id >= 45 && id <= 47) || isDateCode(own.get(id) ?? "");
  });
}

function dated(value: string, from1904: boolean): string {
  const days = Number(value);
  if (!Number.isFinite(days) || days < 0 || days > 2_958_465) return value;
  const iso = new Date(Math.round(((from1904 ? days + 1462 : days) - 25_569) * 86_400) * 1000).toISOString();
  if (days < 1) return iso.slice(11, 19);
  return (days * DAY) % DAY === 0 ? iso.slice(0, 10) : `${iso.slice(0, 10)} ${iso.slice(11, 19)}`;
}

const runs = (xml: string): string =>
  [...xml.replace(/<rPh[\s\S]*?<\/rPh>/g, "").matchAll(/<t(?:\s[^>]*)?>([^<]*)<\/t>/g)].map((each) => plainXml(each[1])).join("");

const column = (ref: string): number =>
  [...(/^[A-Z]{1,3}/.exec(ref)?.[0] ?? "")].reduce((sum, letter) => sum * 26 + letter.charCodeAt(0) - 64, 0);

function sheetText(xml: string, shared: string[], dates: boolean[], from1904: boolean, most: number): string {
  let out = "";
  for (const [row] of xml.matchAll(/<row[\s>][\s\S]*?<\/row>/g)) {
    const cells: string[] = [];
    for (const [cell, tag, inside] of row.matchAll(/<c(\s[^>]*?)?(?:\/>|>([\s\S]*?)<\/c>)/g)) {
      if (!cell || !inside) continue;
      const kind = attribute(tag ?? "", "t");
      const value = plainXml(/<v[^>]*>([^<]*)<\/v>/.exec(inside)?.[1] ?? "");
      const style = Number(attribute(tag ?? "", "s"));
      const shown =
        kind === "s" ? (shared[Number(value)] ?? "")
        : kind === "inlineStr" ? runs(inside)
        : kind === "b" ? (value === "1" ? "TRUE" : "FALSE")
        : !kind && value && dates[style] ? dated(value, from1904)
        : value;
      const at = column(attribute(tag ?? "", "r")) || cells.length + 1;
      while (cells.length < Math.min(at - 1, 500)) cells.push("");
      cells.push(shown.replace(/\s+/g, " "));
    }
    if (cells.some(Boolean)) out += `${cells.join("\t")}\n`;
    if (out.length > most) break;
  }
  return out.trimEnd();
}

function bookText(archive: Archive): string {
  const book = archive.text("xl/workbook.xml");
  const links = new Map<string, string>();
  for (const [tag] of archive.text("xl/_rels/workbook.xml.rels").matchAll(/<Relationship\s[^>]*>/g)) {
    links.set(attribute(tag, "Id"), attribute(tag, "Target").replace(/^\/?(?:xl\/)?/, "xl/"));
  }
  const shared = [...archive.text("xl/sharedStrings.xml").matchAll(/<si>([\s\S]*?)<\/si>|<si\/>/g)].map((each) => runs(each[1] ?? ""));
  const dates = dateStyles(archive.text("xl/styles.xml"));
  const from1904 = /<workbookPr\s[^>]*date1904="(?:1|true)"/.test(book);
  const out: string[] = [];
  let room = MOST_TEXT;
  for (const [tag] of book.matchAll(/<sheet\s[^>]*>/g)) {
    if (room <= 0) break;
    const text = sheetText(archive.text(links.get(attribute(tag, "r:id")) ?? ""), shared, dates, from1904, room);
    room -= text.length;
    out.push(`Sheet “${attribute(tag, "name")}”\n${text}`);
  }
  return out.join("\n\n");
}

export function officeText(bytes: Uint8Array): string | null {
  const archive = unzip(bytes);
  const has = (name: string) => archive.names.includes(name);
  if (has("word/document.xml")) return wordText(archive);
  if (has("ppt/presentation.xml")) return slidesText(archive);
  return has("xl/workbook.xml") ? bookText(archive) : null;
}
