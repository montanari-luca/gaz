import { pickFile, readBase64, readText, stat } from "ardia/fs";
import { said } from "./ask";
import { bytesOf, officeText } from "./office";
import { clipped } from "./transcript";
import type { Attached, Message, Source } from "./transcript";

export type Given = { source: Source } | { file: Attached };
type Found = { kind: string; size: number; modified: number | null };

export const MOST_FILES = 10;
export const FILE_ROOM = 14_000_000;
const MOST_BYTES = 10 * 1024 * 1024;
const MOST_PICTURE = 10_000_000;
const HEAD = 1400;
const SPOILED = 0.05;

const PICTURES: [string, (head: Uint8Array) => boolean][] = [
  ["image/png", (head) => starts(head, [0x89, 0x50, 0x4e, 0x47])],
  ["image/jpeg", (head) => starts(head, [0xff, 0xd8, 0xff])],
  ["image/gif", (head) => starts(head, [0x47, 0x49, 0x46, 0x38])],
  ["image/webp", (head) => starts(head, [0x52, 0x49, 0x46, 0x46]) && starts(head.subarray(8), [0x57, 0x45, 0x42, 0x50])],
];

const starts = (head: Uint8Array, wanted: number[]): boolean => wanted.every((byte, at) => head[at] === byte);
const baseName = (path: string): string => path.split(/[\\/]/).pop() || path;

export function typeOf(base64: string): string {
  const head = bytesOf(base64.slice(0, HEAD));
  const picture = PICTURES.find(([, is]) => is(head));
  if (picture) return picture[0];
  if (String.fromCharCode(...head.subarray(0, 1024)).includes("%PDF-")) return "application/pdf";
  return starts(head, [0x50, 0x4b, 0x03, 0x04]) ? "application/zip" : "";
}

const isText = (text: string): boolean => {
  const sample = text.slice(0, 20_000);
  if (sample.includes("\0")) return false;
  return (sample.match(/\ufffd/g)?.length ?? 0) <= sample.length * SPOILED;
};

const sourceOf = (name: string, text: string): Given => {
  if (!text.trim()) throw new Error("It has no text to read.");
  return { source: { kind: "file", title: name, url: "", ...clipped(text) } };
};

function unreadable(name: string): string {
  if (/\.(heic|heif|tiff?|bmp|avif|svgz)$/i.test(name)) return "Chat can't read this picture format. Save it as JPEG or PNG first.";
  if (/\.(doc|xls|ppt)$/i.test(name)) return "Chat can't read the old Office format. Save it as .docx, .xlsx or .pptx first.";
  return "Chat can't read this kind of file.";
}

async function look(path: string): Promise<Found> {
  const found = (await stat(path)) as Found;
  return found.kind === "symlink" ? { ...found, size: 0 } : found;
}

async function load(path: string): Promise<Given> {
  const name = baseName(path);
  const found = await look(path);
  if (found.kind === "directory") throw new Error("Folders can't be attached.");
  if (found.size > MOST_BYTES) throw new Error("It is over 10 MB.");
  const data = await readBase64(path);
  if (data.length > (MOST_BYTES * 4) / 3 + 4) throw new Error("It is over 10 MB.");
  const type = typeOf(data);
  if (type.startsWith("image/") && data.length > MOST_PICTURE) throw new Error("Pictures can be 7 MB at most.");
  if (type === "application/zip") {
    const text = officeText(bytesOf(data));
    if (text === null) throw new Error(unreadable(name));
    return sourceOf(name, text);
  }
  if (type) return { file: { name, type, path, size: found.size, modified: found.modified ?? 0, data } };
  const text = (await readText(path)).replace(/^\ufeff/, "");
  if (!isText(text)) throw new Error(unreadable(name));
  return sourceOf(name, text);
}

export const nameOf = (given: Given): string => ("file" in given ? given.file.name : given.source.title);
const weight = (given: Given): number => ("file" in given ? (given.file.data?.length ?? 0) : 0);

export async function attach(paths: string[], held: Given[]): Promise<{ given: Given[]; problem: string }> {
  const given: Given[] = [];
  const problems: string[] = [];
  let room = FILE_ROOM - held.reduce((sum, each) => sum + weight(each), 0);
  for (const path of paths) {
    if (held.length + given.length >= MOST_FILES) {
      problems.push(`A message can hold ${MOST_FILES} files.`);
      break;
    }
    try {
      const loaded = await load(path);
      room -= weight(loaded);
      if (room < 0) {
        room += weight(loaded);
        throw new Error("There is no room for it in this message.");
      }
      given.push(loaded);
    } catch (error) {
      problems.push(`${baseName(path)}: ${said(error)}`);
    }
  }
  return { given, problem: problems.join("\n") };
}

export const pick = (): Promise<string[]> => pickFile({ title: "Attach Files", multiple: true });

export async function bringBack(messages: Message[]): Promise<void> {
  const missing = messages.flatMap((message) => message.files ?? []).filter((file) => !file.data && !file.left);
  for (const file of missing) {
    try {
      const found = await look(file.path);
      if (found.size !== file.size || (found.modified ?? 0) !== file.modified) continue;
      const data = await readBase64(file.path);
      if (typeOf(data) === file.type) file.data = data;
    } catch {
      continue;
    }
  }
}

export function dropFiles(messages: Message[], room: number): boolean {
  let held = 0;
  let dropped = false;
  for (const file of messages.flatMap((message) => message.files ?? []).reverse()) {
    if (!file.data || file.left) continue;
    held += file.data.length;
    if (held <= room) continue;
    file.left = true;
    delete file.data;
    dropped = true;
  }
  return dropped;
}

export const filesHeld = (messages: Message[]): number =>
  messages.flatMap((message) => message.files ?? []).reduce((sum, file) => sum + (file.left ? 0 : (file.data?.length ?? 0)), 0);
