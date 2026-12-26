// Lists and changes OMP's skills and MCP servers, from inside OMP.
//
// `omp models` loads this as an extension, without a session: it reads one
// request, a JSON object on a line, answers with one and ends the process.
// Which skills and servers there are, which of them a thread gets, the locks
// and the rules for names are OMP's own code, so that the app tells what OMP
// would do and not what it thinks OMP does.
//
// How the files are changed is in `splices.js`.
//
// No value of a server's environment or headers leaves this process.

import * as fs from "node:fs/promises";
import * as os from "node:os";
import * as path from "node:path";
import { initializeWithSettings, loadCapability, reset } from "@oh-my-pi/pi-coding-agent/discovery";
import { all, lookup } from "@oh-my-pi/pi-coding-agent/config/registry";
import { Settings } from "@oh-my-pi/pi-coding-agent/config/settings";
import { loadSkills } from "@oh-my-pi/pi-coding-agent/extensibility/skills";
import { connectToServer, disconnectServer, listTools } from "@oh-my-pi/pi-coding-agent/mcp/client";
import {
  isBrowserMCPServer,
  isExaMCPServer,
  loadAllMCPConfigs,
  mcpServerOverrideLists,
  validateServerConfig,
} from "@oh-my-pi/pi-coding-agent/mcp/config";
import { validateServerName } from "@oh-my-pi/pi-coding-agent/mcp/config-writer";
import { MCPManager } from "@oh-my-pi/pi-coding-agent/mcp/manager";
import { disposeLocalMcpHost } from "@oh-my-pi/pi-coding-agent/mcp/host/local";
import { resolveMCPTransformContext } from "@oh-my-pi/pi-coding-agent/mcp/transforms";
import { setCommandConfigValuesEnabled } from "@oh-my-pi/pi-coding-agent/config/resolve-config-value";
import { discoverAuthStorage } from "@oh-my-pi/pi-coding-agent";
import { parseFrontmatter } from "@oh-my-pi/pi-utils/frontmatter";

import { attempt, editServers, editSettings, leads, read, same } from "./splices.js";

const OFF = "disabledExtensions";
const ON = "enabledExtensions";
const HIDDEN = "\u2022\u2022\u2022";
/** The most a skill may be: a folder chosen by mistake is not copied. */
const MOST_FILES = 2000;
const MOST_BYTES = 50 * 1024 * 1024;
/** How long a server has to answer when it is tried. */
const TRIES = 45_000;

const exists = (at) => fs.lstat(at).then(() => true, () => false);

// What there is.

/** What OMP's settings say in `folder`, read anew. */
async function look(folder) {
  // OMP keeps what it read, and does not hear of what is written here.
  reset();
  const settings = await Settings.loadReadOnly({ cwd: folder });
  initializeWithSettings(settings);
  const agentDir = settings.getAgentDir();
  const get = (id) => lookup(id)?.get(settings);
  const listed = (of, key) => (Array.isArray(of?.[key]) ? of[key] : []);
  const every = settings.getGlobalSettings();
  const on = get(ON) ?? [];
  let config = path.join(agentDir, "config.yml");
  const other = path.join(agentDir, "config.yaml");
  if (!(await exists(config)) && (await exists(other))) config = other;
  return {
    folder,
    settings,
    agentDir,
    get,
    config,
    ownConfig: path.join(folder, ".omp", "config.yml"),
    servers: path.join(agentDir, "mcp.json"),
    ownServers: path.join(folder, ".omp", "mcp.json"),
    // In each list for all folders, and what is off in this one.
    all: { [OFF]: listed(every, OFF), [ON]: listed(every, ON) },
    off: (get(OFF) ?? []).filter((id) => !on.includes(id)),
    roots: {
      explicit: [],
      mode: "merge",
      configured: get("extensions") ?? [],
      configuredLevel: settings.extensionsSourceLevel(),
    },
  };
}

/** Whose tool something is of: none for OMP's own, and a file at the folder's root by its name. */
const by = ({ provider, providerName, path: at }) => {
  if (provider === "native") return "";
  return provider === "mcp-json" ? path.basename(at) : (providerName ?? provider);
};

async function skillsIn(now) {
  const chosen = {};
  for (const setting of all()) {
    if (setting.id.startsWith("skills.")) chosen[setting.id.slice(7)] = setting.get(now.settings);
  }
  const common = { cwd: now.folder, extensionRoots: now.roots };
  const active = await loadSkills({ ...chosen, ...common, disabledExtensions: now.off });
  const every = await loadSkills({
    ...common,
    customDirectories: chosen.customDirectories,
    disabledExtensions: [],
  });
  const roots = [path.join(now.agentDir, "skills"), path.join(now.folder, ".omp", "skills")];
  const skills = await Promise.all(
    every.skills.map(async (skill) => {
      const raw = await rawName(skill);
      const ids = [...new Set([`skill:${skill.name}`, `skill:${raw}`])];
      const everywhere = !ids.some((id) => now.all[OFF].includes(id) && !now.all[ON].includes(id));
      const here = active.skills.some((of) => of.filePath === skill.filePath);
      const listed = ids.some((id) => now.off.includes(id));
      const own = skill._source.provider === "native";
      const added = own && roots.includes(path.dirname(path.dirname(skill.filePath)));
      return {
        kind: "skill",
        name: skill.name,
        about: skill.description.split(/\s+/).join(" ").trim(),
        path: skill.filePath,
        level: skill._source.level === "project" ? "folder" : "all",
        by: by(skill._source),
        all: skill._source.level === "project" && everywhere ? null : everywhere,
        here,
        why: here || listed ? "" : "OMP's other settings for skills leave it out.",
        removable: added && (await goesOf(skill.filePath)),
        ids,
      };
    }),
  );
  return { skills, problems: every.warnings.map((of) => of.message) };
}

/** What goes with the skill in the file `at`: its folder, and where that is. */
async function goesOf(at) {
  const folder = path.dirname(at);
  const real = await fs.realpath(folder);
  return {
    path: folder,
    leads: real === folder ? "" : real,
    link: (await fs.lstat(folder)).isSymbolicLink(),
    repository: await exists(path.join(folder, ".git")),
  };
}

async function rawName(skill) {
  const { frontmatter } = parseFrontmatter(await read(skill.filePath), { level: "off" });
  const name = frontmatter?.name;
  return typeof name === "string" && name ? name : path.basename(skill.baseDir);
}

/** The servers that a thread that begins now would have. */
function threadGets(now, authStorage) {
  return loadAllMCPConfigs(now.folder, {
    enableProjectConfig: now.get("mcp.enableProjectConfig"),
    allowedServers: now.get("mcp.allowedServers"),
    extensionRoots: now.roots,
    settings: now.settings,
    authStorage,
    filterExa: true,
    // That is seen to here, to say why.
    filterBrowser: false,
    builtinTransforms: resolveMCPTransformContext(now.settings, { evalActive: true }),
  });
}

async function serversIn(now) {
  const text = await read(now.servers);
  const lists = mcpServerOverrideLists(attempt(() => JSON.parse(text)) ?? {});
  const found = await loadCapability("mcps", {
    cwd: now.folder,
    extensionRoots: now.roots,
    includeDisabled: true,
    disabledExtensions: [],
  });
  // Opened only where it counts: whether OMP searches with a key of its own.
  const exa = found.all.some((of) => /exa/i.test(JSON.stringify([of.name, of.url, of.args])));
  const active = await threadGets(now, exa ? await discoverAuthStorage(now.agentDir) : undefined);
  const own = [now.agentDir, path.join(now.folder, ".omp")];
  const browses = now.get("browser.enabled") !== false;
  const first = new Set();
  const servers = found.all.map((of) => {
    const id = `mcp:${of.name}`;
    const { level, provider, path: at } = of._source;
    const second = first.has(of.name);
    first.add(of.name);
    const native = provider === "native";
    const inFolder = level === "project";
    const refused = lists.disabledServers.has(of.name);
    const itself = of.enabled !== false || lists.enabledServers.has(of.name);
    const listed = now.all[OFF].includes(id) && !now.all[ON].includes(id);
    const everywhere = !refused && !listed && (inFolder || itself);
    const loaded = active.sources?.[of.name]?.path === at && Object.hasOwn(active.configs, of.name);
    const replaced = loaded && browses && isBrowserMCPServer(of.name, active.configs[of.name]);
    const here = loaded && !replaced;
    let why = "";
    if (replaced) why = "OMP uses its own browser in its place.";
    else if (!here && second) why = "Another server of this name comes before it.";
    else if (!here && refused) why = "all";
    else if (!here && !inFolder && !itself) why = "all";
    else if (!here && !native && !itself) why = "It is turned off in its own file.";
    else if (!here && itself && !now.off.includes(id)) {
      const dropped = active.dropped?.[of.name];
      if (dropped) why = `OMP leaves it out: ${dropped.reason}.`;
      else if (of._shadowed) why = "It is the same as another one here, by another name.";
      else if (isExaMCPServer(of.name, { ...of, type: of.transport })) {
        why = "OMP searches with Exa itself in its place.";
      } else why = "OMP's other settings leave it out.";
    }
    return {
      kind: "server",
      name: of.name,
      about: "",
      path: at,
      level: inFolder ? "folder" : "all",
      by: by(of._source),
      all: inFolder && everywhere ? null : everywhere,
      here,
      why,
      removable: native && own.includes(path.dirname(at)),
      runs: of.command ? veiled([of.command, ...(of.args ?? []).map(String)]) : [],
      address: of.url ? addressOf(of.url) : "",
      env: Object.keys(of.env ?? {}),
      headers: Object.keys(of.headers ?? {}),
      ids: [id],
      native,
      inFolder,
      itself,
    };
  });
  return { servers, problems: found.warnings };
}

const SECRET =
  /key|token|secret|auth|bearer|credential|header|passw|(^|[^a-z])(pass|pwd|pw|pat|passphrase)([^a-z]|$)/i;
/** `-p`, which is a password's as often as not, and what is not one. */
const PASSES = /^-p(?!(ath|ort|rofile|lugin|roject|ackage|rint)\b)/;
const known = (word) =>
  /^(sk|pk|rk|ghp|gho|ghs|github_pat|glpat|xox[a-z]|AKIA|Bearer)[-_ A-Za-z0-9]/.test(word) ||
  (/^[\w-]{24,}$/.test(word) && /\d/.test(word) && /[A-Za-z]/.test(word));

/** The words of a command, without what may be a key. */
function veiled(words) {
  return words.map((word, at) => {
    const before = at > 1 ? words[at - 1] : "";
    const flag = /^--?\w/.test(before) && !before.includes("=");
    if (flag && (SECRET.test(before) || before === "-p")) return HIDDEN;
    const [, name] = /^([^=\s]+)=/.exec(word) ?? [];
    if (name && (SECRET.test(name) || known(word.slice(name.length + 1)))) return `${name}=${HIDDEN}`;
    if (PASSES.test(word) && word.length > 2) return `-p${HIDDEN}`;
    if (/^[a-z][\w+.-]*:\/\//i.test(word)) return addressOf(word);
    const [, header] = /^([\w-]+):\s*\S/.exec(word) ?? [];
    if (header && SECRET.test(header)) return `${header}: ${HIDDEN}`;
    return known(word) ? HIDDEN : word;
  });
}

/** An address without a password, a query or what looks like a key. */
function addressOf(url) {
  const of = attempt(() => new URL(url));
  if (!of) return HIDDEN;
  const parts = of.pathname.split("/").map((part) => (known(part) ? HIDDEN : part));
  return `${of.protocol}//${of.host}${parts.join("/")}${of.search ? `?${HIDDEN}` : ""}`;
}

async function list(folder) {
  const now = await look(folder);
  const { skills, problems } = await skillsIn(now);
  const { servers, problems: more } = await serversIn(now);
  return { now, items: [...skills, ...servers], problems: [...new Set([...problems, ...more])] };
}

async function find(folder, { kind, name, path: at }) {
  const { now, items } = await list(folder);
  const item = items.find((of) => of.kind === kind && of.name === name && of.path === at);
  if (!item) throw new Error(`${name} is not there any more.`);
  return { now, item };
}

// Changes.

async function turn(folder, request) {
  const { now, item } = await find(folder, request);
  const { on } = request;
  const [ids, id] = [item.ids, item.ids[0]];
  const lists = (key) => ids.map((of) => [key, of]);
  if (request.scope === "all") {
    if (item.kind === "server") {
      const native = item.native && !item.inFolder;
      if (native) await editServers(item.path, enabled(item, on));
      // Lists of names, in the file for all: what is not OMP's to write is off
      // by the first, and on by the second where its own file has it off.
      const [refused, forced] = [!on && !native, on && !native && !item.itself];
      await editServers(now.servers, (text) => {
        const lists = [["disabledServers", refused, on], ["enabledServers", forced, !on]];
        return lists.flatMap(([key, into, out]) => {
          const list = names(text, key);
          const has = list.includes(item.name);
          if (into && !has) return [[[key], [...list, item.name]]];
          if (!out || !has) return [];
          const left = list.filter((of) => of !== item.name);
          return [[[key], left.length ? left : undefined]];
        });
      });
      if (on) await editSettings(now.config, lists(OFF), []);
      return;
    }
    await editSettings(now.config, lists(on ? OFF : ON), on ? [] : [[OFF, id]]);
    return;
  }
  if (!folder) throw new Error("There is no folder to change it for.");
  if (on) {
    if (item.native && item.inFolder) await editServers(item.path, enabled(item, true), folder);
    await editSettings(now.ownConfig, lists(OFF), [], now.all, folder);
    const left = (await look(folder)).off;
    const still = ids.filter((of) => left.includes(of));
    if (still.length) await editSettings(now.ownConfig, [], still.map((of) => [ON, of]), now.all, folder);
  } else if (item.native && item.inFolder) {
    await editServers(item.path, enabled(item, false), folder);
  } else {
    if (now.all[ON].includes(id)) {
      throw new Error(`${now.config} keeps it on for every folder, under ${ON}. Take it out there first.`);
    }
    await editSettings(now.ownConfig, lists(ON), [[OFF, id]], now.all, folder);
  }
}

const names = (of, key) => (Array.isArray(of[key]) ? of[key] : []);

/** What turns a server on or off in the file it is in. */
const enabled = (item, on) => (text) => {
  const server = text.mcpServers?.[item.name];
  if (!server) throw new Error(`${item.name} is not in ${item.path} any more.`);
  if (on ? server.enabled !== false : server.enabled === false) return [];
  return [[["mcpServers", item.name, "enabled"], on ? undefined : false]];
};

/** Takes a server out of its file. A skill is not this one's to delete: the app has the
 * system's trash take the folder that is told, if it is still what the user was shown. */
async function remove(folder, request) {
  const { item } = await find(folder, request);
  if (!item.removable) throw new Error(`${item.name} was not added in OMP, so it is not removed here.`);
  if (item.kind === "server") {
    await editServers(item.path, [[["mcpServers", item.name], undefined]], item.inFolder ? folder : undefined);
    return undefined;
  }
  if (!same(item.removable, request.goes)) {
    throw new Error(`${item.removable.path} is not what it was when it was listed. Nothing was removed.`);
  }
  return { trash: item.removable.path };
}

async function addSkill(folder, { from, scope }) {
  const now = await look(folder);
  let source = from.trim().replace(/^~(?=[\\/]|$)/, os.homedir());
  if (!path.isAbsolute(source)) throw new Error(`Give the whole path, from ${path.resolve("/")} or ~ on.`);
  const named = path.resolve(source);
  // Where a link leads: it is what the user means, and a copy of the link is none.
  source = await fs.realpath(named).catch(() => null);
  if (!source) throw new Error(`${from} is not there.`);
  const of = await fs.stat(source);
  const file = of.isDirectory() ? path.join(source, "SKILL.md") : source;
  if (of.isDirectory() && !(await fs.stat(file).catch(() => null))) throw new Error("There is no SKILL.md in this folder.");
  if (!of.isDirectory() && !/\.md$/i.test(named)) {
    throw new Error("A skill is a Markdown file, or a folder with a SKILL.md.");
  }
  if ((await fs.stat(file)).size > MOST_BYTES) throw new Error("This file is too large for a skill.");
  const { frontmatter } = parseFrontmatter(await fs.readFile(file, "utf8"), { level: "off" });
  if (typeof frontmatter?.description !== "string" || !frontmatter.description.trim()) {
    throw new Error("It has no description at its top, between lines of ---, that says when to use it.");
  }
  if (frontmatter.enabled === false) {
    throw new Error("It has \u201cenabled: false\u201d at its top, so OMP would pass it over.");
  }
  const own = path.basename(named).replace(/\.md$/i, "");
  const base = own.toLowerCase() === "skill" ? path.basename(path.dirname(named)) : own;
  const name = String(frontmatter.name || base);
  if (!/^[\w][\w.-]*$/.test(name)) {
    throw new Error(`\u201c${name}\u201d is no name for a skill: use letters, digits and dashes.`);
  }
  if (of.isDirectory()) await fits(source);
  const root = path.join(scope === "all" ? now.agentDir : path.join(folder, ".omp"), "skills");
  await leads(root, scope === "all" ? undefined : folder);
  const at = path.join(root, name);
  if (at === source || at.startsWith(source + path.sep)) throw new Error("It is there already.");
  await fs.mkdir(root, { recursive: true, mode: 0o700 });
  await fs.mkdir(at).catch((error) => {
    throw error?.code === "EEXIST" ? new Error(`There is a skill called ${name} there already.`) : error;
  });
  try {
    if (of.isDirectory()) {
      const filter = (each) => path.basename(each) !== ".git";
      await fs.cp(source, at, { recursive: true, verbatimSymlinks: true, filter });
      if ((await fs.lstat(file)).isSymbolicLink()) {
        await fs.rm(path.join(at, "SKILL.md"));
        await fs.copyFile(file, path.join(at, "SKILL.md"));
      }
    } else await fs.copyFile(source, path.join(at, "SKILL.md"));
  } catch (error) {
    await fs.rm(at, { recursive: true, force: true });
    throw error;
  }
}

/** Whether a folder is no more than a skill may be. */
async function fits(folder) {
  let [files, bytes] = [0, 0];
  const walk = async (at) => {
    for (const entry of await fs.readdir(at, { withFileTypes: true })) {
      if (entry.name === ".git") continue;
      const each = path.join(at, entry.name);
      if (entry.isDirectory()) await walk(each);
      else bytes += (await fs.lstat(each)).size;
      if (++files > MOST_FILES || bytes > MOST_BYTES) throw new Error("This folder is too large for a skill.");
    }
  };
  await walk(folder);
}

async function addServer(folder, { name, server: given, scope }) {
  const now = await look(folder);
  // In the order OMP writes them, and people read them.
  const order = ["type", "command", "args", "url", "env", "headers"];
  const server = Object.fromEntries(order.filter((key) => key in given).map((key) => [key, given[key]]));
  const wrong = validateServerName(name) ?? validateServerConfig(name, server)[0];
  if (wrong) throw new Error(wrong);
  const at = scope === "all" ? now.servers : now.ownServers;
  await editServers(at, (text) => {
    if (text.mcpServers?.[name]) throw new Error(`There is a server called ${name} there already.`);
    return [[["mcpServers", name], server]];
  }, scope === "all" ? undefined : folder);
}

/** Starts a server that is on here, asks it for its tools and lets it go. */
async function check(folder, { name }) {
  const now = await look(folder);
  // As a thread does, and `omp models` does not.
  setCommandConfigValuesEnabled(true);
  const auth = await discoverAuthStorage(now.agentDir);
  const { configs } = await threadGets(now, auth);
  const config = configs[name];
  if (!config) throw new Error(`${name} is off in this folder.`);
  let ready = config;
  let connection;
  try {
    const manager = new MCPManager(now.folder);
    manager.setAuthStorage(auth);
    ready = await manager.prepareConfig(config);
    const signal = AbortSignal.timeout(TRIES);
    connection = await connectToServer(name, ready, { live: true, cwd: now.folder, signal });
    const tools = await listTools(connection, { signal });
    return { tools: tools.length };
  } catch (error) {
    return { failed: withoutSecrets(String(error?.message ?? error), [config, ready]) };
  } finally {
    if (connection) await disconnectServer(connection);
    // A server runs apart from this process, and would go on after it.
    await disposeLocalMcpHost();
  }
}

/** `said` without any value of the environment and headers, or of an argument that may be a key. */
function withoutSecrets(said, configs) {
  const schemes = /^(bearer|basic|token)$/i;
  const values = configs.flatMap((of) => {
    const shown = veiled([of.command, ...(of.args ?? [])].map(String)).slice(1);
    const args = (of.args ?? []).map(String).filter((arg, at) => shown[at] !== arg);
    const given = [of.env, of.headers].flatMap((values) => Object.values(values ?? {}));
    const url = attempt(() => new URL(of.url));
    const parts = url ? [of.url, url.password, ...url.searchParams.values()] : [];
    const whole = [...given, ...args, ...parts].map(String);
    return whole.flatMap((value) => [value, ...value.split(/[\s=]+/).filter((of) => !schemes.test(of))]);
  });
  // The longest first: one may be a part of another.
  const each = [...new Set(values)].filter(Boolean).sort((a, b) => b.length - a.length);
  const quoted = each.map((value) => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return (each.length ? said.replace(new RegExp(quoted.join("|"), "g"), HIDDEN) : said).slice(0, 600);
}

const DO = { list: () => {}, turn, remove, addSkill, addServer, check };

async function answer(request) {
  // Without a folder it is only what holds for all: there is none in OMP's own,
  // which this is asked for from where nothing is.
  const folder = request.folder || (await Settings.loadReadOnly({ cwd: process.cwd() })).getAgentDir();
  if (!(await fs.stat(folder).catch(() => null))?.isDirectory()) throw new Error(`${folder} is not there.`);
  const came = await DO[request.do](folder, request);
  if (request.do === "check") return { checked: came };
  if (came?.trash) return came;
  const { items, problems } = await list(folder);
  const told = items.map(({ ids, native, inFolder, itself, ...item }) => item);
  return { items: told, problems };
}

async function firstLine() {
  let text = "";
  const decoder = new TextDecoder();
  for await (const chunk of Bun.stdin.stream()) {
    text += decoder.decode(chunk, { stream: true });
    if (text.includes("\n")) break;
  }
  return text;
}

export default async () => {
  let said;
  try {
    said = await answer(JSON.parse(await firstLine()));
  } catch (error) {
    said = { error: String(error?.message ?? error) };
  }
  await Bun.write(Bun.stdout, `${JSON.stringify({ type: "skills", ...said })}\n`);
  // What `omp models` prints is of no use, and may ask the network.
  process.kill(process.pid, "SIGTERM");
  await new Promise(() => {});
};
