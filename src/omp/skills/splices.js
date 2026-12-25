// Changes OMP's files by one splice into the text of each as it is once the
// lock on it is held: comments, order and spacing stay. What comes of it is
// parsed and compared with what is wanted before it is written.

import * as fs from "node:fs/promises";
import * as path from "node:path";
import { reconcileYamlConfig } from "@oh-my-pi/pi-coding-agent/config/yaml-reconcile";
import { withFileLock } from "@oh-my-pi/pi-utils/file-lock";

const SCHEMA =
  "https://raw.githubusercontent.com/can1357/oh-my-pi/main/packages/coding-agent/src/config/mcp-schema.json";

export const record = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
export const same = (one, other) => Bun.deepEquals(one, other);
const gone = (error) => error?.code === "ENOENT" || error?.code === "ENOTDIR";
/** The text of a file, empty where there is none. */
export const read = (at) =>
  fs.readFile(at, "utf8").catch((error) => (gone(error) ? "" : Promise.reject(error)));

/** Where links lead from `at`, be there a file or not yet. */
async function physical(at, links = 0) {
  const to = path.resolve(at);
  const real = await fs.realpath(to).catch(() => null);
  if (real) return real;
  if (links >= 40) throw new Error(`${at} is a link that leads nowhere.`);
  const next = await fs.readlink(to).catch(() => null);
  const from = path.dirname(to);
  if (next !== null) return physical(path.resolve(await fs.realpath(from).catch(() => from), next), links + 1);
  return from === to ? to : path.join(await physical(from, links), path.basename(to));
}

/** Where `at` leads. What a folder brings may not lead out of it, `within` which it is to stay:
 * whoever wrote the folder would choose a file of the user's to be written. */
export async function leads(at, within) {
  const to = await physical(at);
  if (within !== undefined) {
    const way = path.relative(await fs.realpath(within), to);
    if (way === ".." || way.startsWith(`..${path.sep}`) || path.isAbsolute(way)) {
      throw new Error(`${at} is a link that leads out of this folder, to ${to}. Nothing was changed.`);
    }
  }
  return to;
}

const eolOf = (text) => (text.includes("\r\n") ? "\r\n" : "\n");

// Files.

/** Has `splice` change the text of the file at `at`, which others may write too, and which may
 * have to be `within` a folder. */
async function edit(at, within, splice) {
  // By where its folder is: under two names, one lock would be waited for by who holds it.
  const named = path.join(await physical(path.dirname(path.resolve(at))), path.basename(at));
  const target = await leads(at, within);
  // Nothing is made in a folder for a change that is none.
  const now = await read(target);
  if (splice(now) === now) return;
  const change = async () => {
    const before = await read(target);
    const after = splice(before);
    if (after === before) return;
    // It held nothing else; one that a link leads to is not OMP's to delete.
    if (!after.trim() && named === target) return fs.rm(target, { force: true });
    const mode = await fs.stat(target).then((of) => of.mode & 0o777, () => 0o600);
    const next = `${target}.${process.pid}.${crypto.randomUUID()}.tmp`;
    try {
      await fs.writeFile(next, after, { mode });
      await fs.chmod(next, mode);
      await fs.rename(next, target);
    } catch (error) {
      await fs.rm(next, { force: true });
      throw error;
    }
  };
  await fs.mkdir(path.dirname(target), { recursive: true, mode: 0o700 });
  // OMP locks its settings where a link leads, and the servers' file where it is named.
  if (named === target) return withFileLock(named, change);
  return withFileLock(named, () => withFileLock(target, change));
}

// JSON.

const blank = (text, at) => {
  while (at < text.length && " \t\r\n".includes(text[at])) at++;
  return at;
};

/** Where the string or the value that begins at `at` ends. */
function past(text, at) {
  let depth = 0;
  for (; at < text.length; at++) {
    const char = text[at];
    if (char === '"') {
      for (at++; text[at] !== '"'; at++) if (text[at] === "\\") at++;
      if (depth === 0) return at + 1;
    } else if (char === "{" || char === "[") depth++;
    else if (char === "}" || char === "]") {
      if (depth === 0) return at;
      if (--depth === 0) return at + 1;
    } else if (depth === 0 && ", \t\r\n".includes(char)) return at;
  }
  return at;
}

/** The members of the object that begins at `open`, by where they are. */
function membersAt(text, open) {
  const members = [];
  let at = blank(text, open + 1);
  while (at < text.length && text[at] !== "}") {
    const start = at;
    const named = past(text, at);
    const value = blank(text, blank(text, named) + 1);
    const end = past(text, value);
    members.push({ key: JSON.parse(text.slice(start, named)), start, value, end });
    at = blank(text, end);
    if (text[at] === ",") at = blank(text, at + 1);
  }
  return { open, close: at, members };
}

const indentAt = (text, at) => /^[ \t]*/.exec(text.slice(text.lastIndexOf("\n", at - 1) + 1))[0];

/** `text` with `value` at `keys`, or without what is there for none. */
function jsonSplice(text, keys, value) {
  const unit = /\n([ \t]+)"/.exec(text)?.[1] ?? "  ";
  const eol = eolOf(text);
  let object = membersAt(text, blank(text, 0));
  for (const [depth, key] of keys.entries()) {
    const at = object.members.findLastIndex((member) => member.key === key);
    const member = object.members[at];
    const last = depth === keys.length - 1;
    // What is there in the place of an object holds nothing.
    if (member && !last && text[member.value] === "{") {
      object = membersAt(text, member.value);
      continue;
    }
    if (value === undefined) {
      if (!member || !last) return text;
      const [before, after] = [object.members[at - 1], object.members[at + 1]];
      const [from, to] = after
        ? [member.start, after.start]
        : before
          ? [before.end, member.end]
          : [object.open + 1, object.close];
      return text.slice(0, from) + text.slice(to);
    }
    const whole = keys.slice(depth + 1).reduceRight((inner, name) => ({ [name]: inner }), value);
    const written = (indent) => JSON.stringify(whole, null, unit).replaceAll("\n", eol + indent);
    if (member) {
      const lines = text.slice(member.value, member.end).includes("\n");
      const now = lines ? written(indentAt(text, member.start)) : inline(whole);
      return text.slice(0, member.value) + now + text.slice(member.end);
    }
    const before = object.members.at(-1);
    if (before && !text.slice(object.open, object.members[0].start).includes("\n")) {
      return `${text.slice(0, before.end)}, ${JSON.stringify(key)}: ${inline(whole)}${text.slice(before.end)}`;
    }
    const outer = indentAt(text, object.open);
    const indent = before ? indentAt(text, before.start) : outer + unit;
    const added = `${eol}${indent}${JSON.stringify(key)}: ${written(indent)}`;
    if (before) return `${text.slice(0, before.end)},${added}${text.slice(before.end)}`;
    return `${text.slice(0, object.open + 1)}${added}${eol}${outer}${text.slice(object.close)}`;
  }
  return text;
}

/** On one line, with room between its parts. */
function inline(value) {
  if (Array.isArray(value)) return `[${value.map(inline).join(", ")}]`;
  if (!record(value)) return JSON.stringify(value);
  const members = Object.entries(value).map(([key, of]) => `${JSON.stringify(key)}: ${inline(of)}`);
  return members.length ? `{ ${members.join(", ")} }` : "{}";
}

/** Sets each of `changes` (keys, value) in the servers' file at `at`, `within` a folder's own. */
export function editServers(at, changes, within) {
  return edit(at, within, (before) => {
    let text = before.trim() ? before : `${JSON.stringify({ $schema: SCHEMA, mcpServers: {} }, null, 2)}\n`;
    const wants = typeof changes === "function" ? changes(parsed(text, at)) : changes;
    if (!wants.length) return before;
    for (const change of wants) {
      const [keys, value] = change;
      const wanted = parsed(text, at);
      let of = wanted;
      for (const key of keys.slice(0, -1)) of = of[key] = record(of[key]) ? of[key] : {};
      if (value === undefined) delete of[keys.at(-1)];
      else of[keys.at(-1)] = value;
      const next = jsonSplice(text, keys, value);
      // OMP writes the whole anew, always.
      const anew = () => JSON.stringify(wanted, null, 2).replaceAll("\n", eolOf(text));
      text = same(attempt(() => JSON.parse(next)), wanted) ? next : anew();
    }
    return text;
  });
}

export const attempt = (of) => {
  try {
    return of();
  } catch {
    return undefined;
  }
};

function parsed(text, at) {
  const value = attempt(() => JSON.parse(text));
  if (record(value)) return value;
  throw new Error(`${at} is not valid JSON, so OMP passes it over. Nothing was changed.`);
}

// YAML: only lists of names at the top.

const scalar = (id) => (/^\w+:[\w./~-]*[\w~]$/.test(id) ? id : JSON.stringify(id));

/** Where the line that `at` is in ends: at its line break, or the end. */
const lineEnd = (text, at) => (text.indexOf("\n", at) + 1 || text.length + 1) - 1;
const lineStart = (text, at) => text.lastIndexOf("\n", at - 1) + 1;

/** Where the list `key` is in `text`: its key's line, and its items. */
function listAt(text, key) {
  const head = new RegExp(`^(?:${key}|"${key}"|'${key}')[ \\t]*:`, "m").exec(text);
  if (!head) return null;
  const from = head.index + head[0].length;
  if (text.slice(from, lineEnd(text, from)).trim().startsWith("[")) {
    const open = text.indexOf("[", from);
    const [items, close] = bracketed(text, open);
    return { head: head.index, flow: true, items, open, close, end: lineEnd(text, close) + 1 };
  }
  const items = [];
  let end = lineEnd(text, from) + 1;
  for (let at = end; at < text.length; ) {
    const next = lineEnd(text, at) + 1;
    const of = text.slice(at, next);
    if (/^[^\s#-]/.test(of) || /^---/.test(of)) break;
    if (/^\s*- /.test(of)) items.push({ start: at, end: next });
    at = next;
  }
  return { head: head.index, flow: false, items, end };
}

/** The items of the list in brackets that begins at `open`, and where it ends. */
function bracketed(text, open) {
  const items = [];
  let [start, end, quote] = [-1, -1, ""];
  for (let at = open + 1; at < text.length; at++) {
    const char = text[at];
    if (quote) {
      if (quote === '"' && char === "\\") at++;
      else if (char === quote) quote = "";
      end = at + 1;
    } else if (char === "#" && /\s/.test(text[at - 1])) at = lineEnd(text, at);
    else if (char === "," || char === "]") {
      if (start >= 0) items.push({ start, end });
      start = -1;
      if (char === "]") return [items, at];
    } else if (!/\s/.test(char)) {
      if (start < 0) {
        start = at;
        if (char === '"' || char === "'") quote = char;
      }
      end = at + 1;
    }
  }
  return [items, text.length];
}

/** The line of an item in brackets that has it to itself, with its comment. */
function ownLine(text, { start, end }) {
  const [from, to] = [lineStart(text, start), lineEnd(text, end)];
  const alone = !text.slice(from, start).trim() && /^\s*,?\s*(#.*)?$/.test(text.slice(end, to));
  return alone ? { from, to } : null;
}

const itemOf = (text, { start, end }, flow) => {
  const of = text.slice(start, end);
  return attempt(() => Bun.YAML.parse(flow ? of : of.replace(/^\s*- /, "")));
};

function yamlAdd(text, key, id) {
  const eol = eolOf(text);
  const list = listAt(text, key);
  const closed = (part) => (part && !part.endsWith("\n") ? part + eol : part);
  if (!list) return `${closed(text)}${key}:${eol}  - ${scalar(id)}${eol}`;
  const last = list.items.at(-1);
  if (!list.flow) {
    const indent = last ? /^\s*/.exec(text.slice(last.start, last.end))[0] : "  ";
    const at = last ? last.end : list.end;
    return `${closed(text.slice(0, at))}${indent}- ${scalar(id)}${eol}${text.slice(at)}`;
  }
  const own = last && ownLine(text, last);
  if (!own) {
    const at = last ? last.end : list.open + 1;
    return `${text.slice(0, at)}${last ? ", " : ""}${scalar(id)}${text.slice(at)}`;
  }
  const rest = text.slice(last.end, own.to).replace(/\r$/, "");
  const [before, after] = /^\s*,/.test(rest) ? ["", ","] : [",", ""];
  const line = `${eol}${text.slice(own.from, last.start)}${scalar(id)}${after}`;
  return text.slice(0, last.end) + before + rest + line + text.slice(last.end + rest.length);
}

function yamlRemove(text, key, id) {
  for (;;) {
    const list = listAt(text, key);
    const at = list ? list.items.findIndex((item) => itemOf(text, item, list.flow) === id) : -1;
    if (at < 0) return text;
    const item = list.items[at];
    const own = list.flow ? ownLine(text, item) : { from: item.start, to: item.end - 1 };
    if (list.items.length > 1) {
      let [from, to] = own ? [own.from, own.to + 1] : [item.start, item.end];
      // The comment behind the one before it is that one's.
      const before = own || at === 0 ? "" : text.slice(list.items[at - 1].end, item.start);
      if (before && !before.includes("#")) from = list.items[at - 1].end;
      else if (before) from = item.start;
      else if (!own) to = list.items[1].start;
      text = text.slice(0, from) + text.slice(to);
      continue;
    }
    // An empty list is not no list: it would undo those of all folders. The
    // comments that are lines of their own are not the item's.
    const [first, last, after] = list.flow
      ? [lineEnd(text, list.open) + 1, lineStart(text, list.close), list.end]
      : [lineEnd(text, list.head) + 1, item.start, item.end];
    let kept = "";
    for (let from = first; from < last; from = lineEnd(text, from) + 1) {
      const line = text.slice(from, lineEnd(text, from) + 1);
      if (/^\s*(#|$)/.test(line)) kept += line;
    }
    text = text.slice(0, list.head) + kept + text.slice(after);
  }
}

/** Takes the ids `out` of the lists in the settings at `at`, and adds `into` ([list, id]). Those of
 * a folder have `others`, the lists that hold for all, and stay `within` it. */
export function editSettings(at, out, into, others, within) {
  return edit(at, within, (before) => {
    const now = before.trim() ? attempt(() => Bun.YAML.parse(before)) : {};
    if (now !== null && !record(now)) {
      throw new Error(`${at} cannot be read as settings. Nothing was changed.`);
    }
    const wanted = structuredClone(now ?? {});
    let text = before;
    const does = [];
    for (const [key, id] of out) {
      if (!Array.isArray(wanted[key]) || !wanted[key].includes(id)) continue;
      wanted[key] = wanted[key].filter((of) => of !== id);
      if (!wanted[key].length) delete wanted[key];
      text = yamlRemove(text, key, id);
      does.push(`take ${id} out of ${key}`);
    }
    for (const [key, id] of into) {
      const list = wanted[key];
      if (Array.isArray(list) && list.includes(id)) continue;
      if (others?.[key]?.length && Object.hasOwn(wanted, key) && !list?.length) {
        throw new Error(
          `${key} is empty in ${at}, which turns on here all that is off for all folders. ` +
            "That would be undone. Take the empty list out first.",
        );
      }
      wanted[key] = [...(Array.isArray(list) ? list : []), id];
      text = yamlAdd(text, key, id);
      does.push(`add ${id} to ${key}`);
    }
    if (same(attempt(() => Bun.YAML.parse(text)) ?? {}, wanted)) return text;
    // OMP writes the whole anew, without its comments where it finds no other way.
    const anew = attempt(() => reconcileYamlConfig(at, before, wanted));
    const comments = (of) => of.split("#").length;
    if (anew !== undefined && comments(anew) >= comments(before)) return anew;
    throw new Error(
      `${at} cannot be changed from here without losing comments in it, so nothing was. ` +
        `Do it by hand there: ${does.join(", and ")}.`,
    );
  });
}
