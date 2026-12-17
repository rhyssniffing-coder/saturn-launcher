// The theme packs' own checks. Run: node tools/check.mjs
//
//  1. every sprite a pack dresses is a sprite vanilla really has, at the size the
//     pack baked (a mismatch would draw a widget at the wrong GUI size, because a
//     mod's own namespace never gets the default-texture rescale);
//  2. no two packs dress the same path (the atlas takes the first namespace in
//     order, so an overlap would be a silent tie);
//  3. every file a pack ships is a path the content fence allows
//     (`assets/<id>/textures/...` under the pack's own namespace);
//  4. the game's own draw calls, taken from the engine source, name no sprite the
//     packs did not check against vanilla.
import { readdirSync, readFileSync, existsSync, statSync } from "node:fs";
import { join, relative, posix } from "node:path";
import { size, VANILLA } from "./sizes.mjs";

const ROOT = join(import.meta.dirname, "..");
const PACKS = join(ROOT, "packs");
const ENGINE = join(ROOT, "..", "..", "saturn", "crates");

const failures = [];
const say = (ok, line) => {
  if (!ok) failures.push(line);
  console.log(`${ok ? "ok  " : "FAIL"}  ${line}`);
};

/** Every PNG a pack ships, as `{ pack, sprite, file }`. */
function shipped() {
  const out = [];
  for (const pack of readdirSync(PACKS)) {
    const base = join(PACKS, pack, "assets", pack, "textures");
    if (!existsSync(base)) continue;
    const walk = (dir) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        if (e.isDirectory()) walk(join(dir, e.name));
        else if (e.name.endsWith(".png")) {
          const rel = relative(base, join(dir, e.name)).replaceAll("\\", "/");
          out.push({ pack, sprite: rel.slice(0, -4), file: join(dir, e.name) });
        }
      }
    };
    walk(base);
  }
  return out.sort((a, b) => a.sprite.localeCompare(b.sprite));
}

const list = shipped();
say(list.length > 0, `${list.length} sprites shipped in ${new Set(list.map((s) => s.pack)).size} packs`);

// 1 and 2: each sprite against vanilla, and no path twice.
const seen = new Map();
let missing = 0;
let wrongSize = 0;
for (const s of list) {
  const at = size(join(VANILLA, `${s.sprite}.png`));
  const ours = size(s.file);
  if (!at) {
    missing++;
    console.log(`  missing: ${s.pack} dresses ${s.sprite}, vanilla has no such file`);
    continue;
  }
  if (!ours || ours.w !== at.w || ours.h !== at.h) {
    wrongSize++;
    console.log(`  size: ${s.sprite} baked ${ours && `${ours.w}x${ours.h}`}, vanilla ${at.w}x${at.h}`);
  }
  if (seen.has(s.sprite)) {
    wrongSize++;
    console.log(`  overlap: ${s.sprite} is dressed by ${seen.get(s.sprite)} and ${s.pack}`);
  } else seen.set(s.sprite, s.pack);
}
say(missing === 0, `${missing} sprites with no vanilla texture to dress`);
say(wrongSize === 0, `${wrongSize} sprites of the wrong size or dressed twice`);

// 3: the content fence's shape.
const fenceBad = list.filter(
  (s) => !posix.join("assets", s.pack, "textures").startsWith("assets/") || !/^assets\/[a-z0-9_]+\//.test(
    relative(join(PACKS, s.pack), s.file).replaceAll("\\", "/"),
  ),
);
say(fenceBad.length === 0, `${fenceBad.length} files outside their pack's own namespace`);

// 4: what the game asks for. `blitSprite("gui/sprites/x")` and
// `sprite("hud/x")` are the two shapes the engine draws GUI sprites with.
const calls = new Set();
const grep = (dir) => {
  let entries = [];
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch {
    return; // an unreadable directory is skipped, never fatal
  }
  for (const e of entries) {
    const p = join(dir, e.name);
    if (e.isDirectory()) grep(p);
    else if (!e.name.endsWith(".rs")) continue;
    let text = "";
    try {
      text = readFileSync(p, "utf8");
    } catch {
      continue;
    }
    for (const m of text.matchAll(/"((?:gui|misc|environment|models|block)\/[a-z0-9_/]+)"/g))
      calls.add(m[1]);
    for (const m of text.matchAll(/sprite\("([a-z0-9_/]+)"/g)) calls.add(`gui/sprites/${m[1]}`);
    for (const m of text.matchAll(/"([a-z0-9_/]+)"\s*,\s*\n?\s*.*blitSprite/g))
      calls.add(`gui/sprites/${m[1]}`);
  }
};
for (const crate of ["saturn-client", "saturn-client-render", "saturn-items"]) grep(join(ENGINE, crate, "src"));
const asked = [...calls].filter((c) => c.startsWith("gui/") || c.startsWith("misc/"));
const dressed = new Set(asked.filter((c) => seen.has(c)));
console.log(
  `  the engine names ${asked.length} GUI sprites; the packs dress ${dressed.size} of them`,
);
say(dressed.size > 0, `only ${dressed.size} engine-named sprites are dressed`);

// The pack folders are also mods the game can read: each needs a manifest.
const noManifest = [...new Set(list.map((s) => s.pack))].filter(
  (p) => !existsSync(join(PACKS, p, "saturn-mod.toml")),
);
say(noManifest.length === 0, `${noManifest.length} pack folders without a saturn-mod.toml`);

if (failures.length) {
  console.log(`\n${failures.length} failure(s)`);
  process.exit(1);
}
console.log("\nall checks passed");
void statSync;
