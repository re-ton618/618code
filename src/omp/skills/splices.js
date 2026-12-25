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
const physical = (at) => fs.realpath(at).catch(() => path.resolve(at));

// Files.

/** Has `splice` change the text of the file at `at`, which others may write too. */
async function edit(at, splice) {
  // Nothing is made in a folder for a change that is none.
  const now = await read(at);
  if (splice(now) === now) return;
  await fs.mkdir(path.dirname(at), { recursive: true, mode: 0o700 });
  const [named, target] = [path.resolve(at), await physical(at)];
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
  let object = membersAt(text, blank(text, 0));
  for (const [depth, key] of keys.entries()) {
    const at = object.members.findLastIndex((member) => member.key === key);
    const member = object.members[at];
    const last = depth === keys.length - 1;
    if (member && !last) {
      object = membersAt(text, member.value);
      continue;
    }
    if (value === undefined) {
      if (!member) return text;
      const [before, after] = [object.members[at - 1], object.members[at + 1]];
      const [from, to] = after
        ? [member.start, after.start]
        : before
          ? [before.end, member.end]
          : [object.open + 1, object.close];
      return text.slice(0, from) + text.slice(to);
    }
    const whole = keys.slice(depth + 1).reduceRight((inner, name) => ({ [name]: inner }), value);
    const written = (indent) => JSON.stringify(whole, null, unit).replaceAll("\n", `\n${indent}`);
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
    const added = `\n${indent}${JSON.stringify(key)}: ${written(indent)}`;
    if (before) return `${text.slice(0, before.end)},${added}${text.slice(before.end)}`;
    return `${text.slice(0, object.open + 1)}${added}\n${outer}${text.slice(object.close)}`;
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

/** Sets each of `changes` (keys, value) in the servers' file at `at`. */
export function editServers(at, changes) {
  return edit(at, (before) => {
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
      text = same(attempt(() => JSON.parse(next)), wanted) ? next : JSON.stringify(wanted, null, 2);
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

/** Where the list `key` is in `text`: its key's line, and its items. */
function listAt(text, key) {
  const head = new RegExp(`^(?:${key}|"${key}"|'${key}')[ \\t]*:`, "m").exec(text);
  if (!head) return null;
  const line = (at) => (text.indexOf("\n", at) + 1 || text.length + 1) - 1;
  const from = head.index + head[0].length;
  const first = text.slice(from, line(from)).trim();
  if (first.startsWith("[")) {
    const items = [];
    const open = text.indexOf("[", from);
    let [at, start, quote] = [open + 1, open + 1, ""];
    for (; at < text.length; at++) {
      const char = text[at];
      if (quote) {
        if (quote === '"' && char === "\\") at++;
        else if (char === quote) quote = "";
      } else if (char === '"' || char === "'") quote = char;
      else if (char === "," || char === "]") {
        if (text.slice(start, at).trim()) items.push({ start, end: at });
        if (char === "]") break;
        start = at + 1;
      }
    }
    return { head: head.index, flow: true, items, open, close: at, end: line(at) + 1 };
  }
  const items = [];
  let end = line(from) + 1;
  for (let at = end; at < text.length; ) {
    const next = line(at) + 1;
    const of = text.slice(at, next);
    if (/^[^\s#-]/.test(of) || /^---/.test(of)) break;
    if (/^\s*- /.test(of)) items.push({ start: at, end: next });
    at = next;
  }
  return { head: head.index, flow: false, items, end };
}

const itemOf = (text, { start, end }, flow) => {
  const of = text.slice(start, end);
  return attempt(() => Bun.YAML.parse(flow ? of : of.replace(/^\s*- /, "")));
};

function yamlAdd(text, key, id) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const list = listAt(text, key);
  const closed = (part) => (part && !part.endsWith("\n") ? part + eol : part);
  if (!list) return `${closed(text)}${key}:${eol}  - ${scalar(id)}${eol}`;
  const last = list.items.at(-1);
  if (list.flow) {
    const at = last ? last.start + text.slice(last.start, last.end).trimEnd().length : list.open + 1;
    return `${text.slice(0, at)}${last ? ", " : ""}${scalar(id)}${text.slice(at)}`;
  }
  const indent = last ? /^\s*/.exec(text.slice(last.start, last.end))[0] : "  ";
  const at = last ? last.end : list.end;
  return `${closed(text.slice(0, at))}${indent}- ${scalar(id)}${eol}${text.slice(at)}`;
}

function yamlRemove(text, key, id) {
  for (;;) {
    const list = listAt(text, key);
    const at = list ? list.items.findIndex((item) => itemOf(text, item, list.flow) === id) : -1;
    if (at < 0) return text;
    const item = list.items[at];
    if (list.items.length > 1) {
      const [from, to] = !list.flow
        ? [item.start, item.end]
        : at > 0
          ? [item.start - 1, item.end]
          : [item.start, list.items[1].start + /^\s*/.exec(text.slice(list.items[1].start))[0].length];
      text = text.slice(0, from) + text.slice(to);
    } else if (list.flow) {
      text = text.slice(0, list.head) + text.slice(list.end);
    } else {
      // An empty list is not no list: it would undo those of all folders.
      const kept = text.slice(list.end, item.start) + text.slice(item.end);
      text = text.slice(0, list.head) + kept;
    }
  }
}

/** Takes the ids `out` of the lists in the settings at `at`, and adds `into` ([list, id]). */
export function editSettings(at, out, into, others) {
  return edit(at, (before) => {
    const now = before.trim() ? attempt(() => Bun.YAML.parse(before)) : {};
    if (now !== null && !record(now)) {
      throw new Error(`${at} cannot be read as settings. Nothing was changed.`);
    }
    const wanted = structuredClone(now ?? {});
    let text = before;
    for (const [key, id] of out) {
      if (!Array.isArray(wanted[key]) || !wanted[key].includes(id)) continue;
      wanted[key] = wanted[key].filter((of) => of !== id);
      if (!wanted[key].length) delete wanted[key];
      text = yamlRemove(text, key, id);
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
    }
    if (same(attempt(() => Bun.YAML.parse(text)) ?? {}, wanted)) return text;
    return reconcileYamlConfig(at, before, wanted);
  });
}
