import { test } from "node:test";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { constants, deflateRawSync } from "node:zlib";

import { zip } from "./zip.ts";
import { bytesOf, inflate, officeText, plainXml, unzip, utf8 } from "../src/office.ts";

test("base64 and UTF-8 come out as they went in, whatever their length", () => {
  for (let size = 0; size < 70; size++) {
    const bytes = randomBytes(size);
    assert.deepEqual(Buffer.from(bytesOf(bytes.toString("base64"))), bytes);
  }
  const text = `plain é ł 漢字 🫖 ${"ab".repeat(5000)}`;
  assert.equal(utf8(Buffer.from(text)), text);
  assert.equal(utf8(Uint8Array.of(0x61, 0xff, 0xe2, 0x82, 0x62)), "a\ufffd\ufffdb");
});

test("everything zlib packs is unpacked the same", () => {
  const samples = [
    Buffer.alloc(0),
    Buffer.from("a"),
    Buffer.from("tea ".repeat(40_000)),
    randomBytes(70_000),
    Buffer.concat([randomBytes(300), Buffer.alloc(66_000, 7), randomBytes(300)]),
    Buffer.from(Array.from({ length: 30_000 }, (_, at) => `${at * 7919}<w:t>${at % 97}</w:t>`).join("")),
  ];
  for (const sample of samples) {
    for (const level of [0, 1, 6, 9]) {
      for (const strategy of [constants.Z_DEFAULT_STRATEGY, constants.Z_FIXED, constants.Z_HUFFMAN_ONLY]) {
        const packed = deflateRawSync(sample, { level, strategy });
        assert.ok(sample.equals(Buffer.from(inflate(packed, sample.length))), `${sample.length} ${level} ${strategy}`);
      }
    }
  }
});

test("a damaged file is refused and never read past its end", () => {
  const packed = deflateRawSync(Buffer.from("tea and cake ".repeat(500)));
  for (let cut = 0; cut < packed.length; cut++) assert.throws(() => inflate(packed.subarray(0, cut), 6500));
  for (let at = 0; at < packed.length; at++) {
    const bent = Buffer.from(packed);
    bent[at] ^= 0x55;
    try {
      assert.ok(inflate(bent, 6500).length <= 6500);
    } catch (error) {
      assert.match(String(error), /damaged/);
    }
  }
  assert.throws(() => unzip(Buffer.from("PK\u0003\u0004 nothing here")), /damaged/);
  const whole = zip({ "word/document.xml": "<w:t>hi</w:t>" });
  for (let cut = 1; cut < whole.length; cut++) assert.throws(() => officeText(whole.subarray(0, cut)), /damaged/);
});

test("a small file that unpacks to too much is refused before it is unpacked", () => {
  const bomb = zip({ "word/document.xml": Buffer.alloc(30_000_000, 32) });
  assert.ok(bomb.length < 100_000);
  assert.throws(() => officeText(bomb), /too much/);
});

test("a Word document reads as its paragraphs, tables and breaks", () => {
  const body = [
    "<w:p><w:r><w:t>Tea &amp; cake</w:t></w:r></w:p>",
    '<w:p><w:r><w:t xml:space="preserve">One </w:t></w:r><w:r><w:t>line</w:t><w:br/><w:t>next</w:t><w:tab/><w:t>tab</w:t></w:r></w:p>',
    "<w:p><w:del><w:r><w:delText>gone</w:delText></w:r></w:del></w:p>",
    "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
  ].join("");
  const text = officeText(zip({ "word/document.xml": `<w:document><w:body>${body}</w:body></w:document>` }));
  assert.equal(text, "Tea & cake\nOne line\nnext\ttab\n\nA | B");
});

test("slides read in order, each under its number", () => {
  const slide = (...lines: string[]) => lines.map((line) => `<a:p><a:r><a:t>${line}</a:t></a:r></a:p>`).join("");
  const text = officeText(
    zip({
      "ppt/presentation.xml": "<p/>",
      "ppt/slides/slide10.xml": slide("Last"),
      "ppt/slides/slide2.xml": slide("Second", "point"),
      "ppt/slides/slide1.xml": slide("First"),
    }),
  );
  assert.equal(text, "Slide 1\nFirst\n\nSlide 2\nSecond\npoint\n\nSlide 3\nLast");
});

test("a workbook reads as rows with its words, dates and gaps in place", () => {
  const text = officeText(
    zip({
      "xl/workbook.xml": '<workbook><sheets><sheet name="Costs &amp; more" sheetId="1" r:id="rId1"/></sheets></workbook>',
      "xl/_rels/workbook.xml.rels": '<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>',
      "xl/sharedStrings.xml": "<sst><si><t>Item</t></si><si><r><t>Ra</t></r><r><t>ted</t></r></si></sst>",
      "xl/styles.xml": '<styleSheet><numFmts><numFmt numFmtId="170" formatCode="&quot;day&quot; 0.0"/></numFmts><cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="170"/></cellXfs></styleSheet>',
      "xl/worksheets/sheet1.xml": [
        '<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row>',
        '<row r="2"><c r="A2" s="1"><v>46387</v></c><c r="B2" s="2"><v>4.5</v></c><c r="C2" t="b"><v>1</v></c><c r="D2" t="inlineStr"><is><t>in</t></is></c><c r="E2"/></row>',
        "</sheetData></worksheet>",
      ].join(""),
    }),
  );
  assert.equal(text, "Sheet “Costs & more”\nItem\t\tRated\n2026-12-31\t4.5\tTRUE\tin");
});

test("another kind of archive isn't taken for a document", () => {
  assert.equal(officeText(zip({ "readme.txt": "hi" })), null);
  assert.equal(plainXml("&lt;b&gt; &#233; &#x1F375; &nope; &#0;"), "<b> é 🍵 &nope; &#0;");
});
