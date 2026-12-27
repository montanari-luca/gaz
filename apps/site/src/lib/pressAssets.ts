import { readFileSync } from "node:fs";
import sharp from "sharp";
import { COLOURS, FACTS, LONG, SHORT, SHOTS, SITE, ZIP_NAME, colour } from "../data/press";
import { zip } from "./zip";

const repoRoot = `${process.cwd()}/../..`;
const siteRoot = process.cwd();

const markSource = readFileSync(`${siteRoot}/src/assets/ardia-mark.svg`, "utf8");
const oneColourMark = (fill: string) => markSource.replace(/fill="#[0-9A-Fa-f]{6}"/g, `fill="${fill}"`);

export const MARK_SVGS: Record<string, string> = {
  "mark-black": oneColourMark(colour("Ink")),
  "mark-white": oneColourMark("#FFFFFF"),
};

const svgToPng = (svg: string) => sharp(Buffer.from(svg), { density: 144 }).resize({ width: 2048 }).png({ compressionLevel: 9 }).toBuffer();

const builders: Record<string, () => Promise<Buffer> | Buffer> = {
  "ardia-app-icon.svg": () =>
    readFileSync(`${siteRoot}/src/assets/app-icon.svg`),
  "ardia-app-icon.png": () =>
    readFileSync(`${repoRoot}/crates/ardia-app/resources/AppIcon.appiconset/icon_512x512_2x.png`),
  "ardia-mark-painted.png": () =>
    sharp(`${siteRoot}/src/assets/ardia-mark.png`).trim({ threshold: 16 }).png({ compressionLevel: 9 }).toBuffer(),
  ...Object.fromEntries(
    Object.entries(MARK_SVGS).flatMap(([id, svg]) => [
      [`ardia-${id}.svg`, () => Buffer.from(svg)],
      [`ardia-${id}.png`, () => svgToPng(svg)],
    ]),
  ),
  ...Object.fromEntries(
    SHOTS.map(({ id }) => [
      `ardia-screenshot-${id}.jpg`,
      () => sharp(`${siteRoot}/src/assets/shots/${id}.webp`).jpeg({ quality: 92, mozjpeg: true }).toBuffer(),
    ]),
  ),
};

export const PRESS_FILES = Object.keys(builders);

const built = new Map<string, Promise<Buffer>>();
export const pressFile = (name: string) => {
  if (!built.has(name)) built.set(name, Promise.resolve(builders[name]!()));
  return built.get(name)!;
};

const readme = () =>
  [
    "Gaz press kit",
    "",
    SHORT,
    "",
    LONG,
    "",
    ...FACTS.map((f) => `${f.term}: ${f.href ?? f.value}`),
    "",
    "Colors",
    ...COLOURS.map((c) => `${c.name} ${c.hex}: ${c.use}`),
    "",
    "Use the logos as they are: no redrawing, recoloring, stretching or effects.",
    "Gaz isn’t affiliated with Google or The Browser Company. Arc, Dia and Chrome are their trademarks.",
    `More at https://${SITE}/press`,
    "",
  ].join("\n");

const zipEntryPath = (name: string) =>
  name.startsWith("ardia-screenshot-") ? `screenshots/${name}` : `logo/${name}`;

let kit: Promise<Buffer> | undefined;
export const pressZip = () =>
  (kit ??= Promise.all(PRESS_FILES.map(async (name) => ({ path: zipEntryPath(name), data: await pressFile(name) }))).then(
    (files) => zip(ZIP_NAME.replace(/\.zip$/, ""), [{ path: "README.txt", data: Buffer.from(readme(), "utf8") }, ...files]),
  ));
