// The vanilla sprite sizes the theme packs are baked to: a theme PNG must be the
// same size as the sprite it dresses, because the game draws GUI sprites at their
// texture's own size (HudAtlas packs them as they are; `gui/sprites/...` has no
// nine-slice metadata outside `assets/minecraft/textures`, which a mod may not
// ship). Run: node tools/sizes.mjs [sprite ...]
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const VANILLA =
  process.env.SATURN_VANILLA ??
  "C:/Users/Gaming Center/Documents/New folder/MC-SMP/rust-port/saturn/.local/prepared-26.3/assets/minecraft/textures";
export { VANILLA };

/** PNG IHDR width and height, or null when the file is not a PNG. */
export function size(path) {
  let b;
  try {
    b = readFileSync(path);
  } catch {
    return null;
  }
  if (b.length < 24 || b.readUInt32BE(0) !== 0x8950_4e47) return null;
  return { w: b.readUInt32BE(16), h: b.readUInt32BE(20), color: b[25], depth: b[24] };
}

/** Every PNG under the vanilla textures folder, as `gui/...` sprite names. */
export function vanillaSprites(folders = ["gui", "misc"]) {
  const out = [];
  const walk = (dir) => {
    let entries;
    // An unreadable directory is skipped, never fatal: the walk covers the whole
    // tree, and one locked folder must not stop it.
    try {
      entries = readdirSync(dir);
    } catch {
      return;
    }
    for (const name of entries) {
      const p = join(dir, name);
      let s;
      try {
        s = statSync(p);
      } catch {
        continue;
      }
      if (s.isDirectory()) walk(p);
      else if (name.endsWith(".png")) {
        const at = VANILLA.length + 1;
        out.push(relative(VANILLA, p).slice(0, -4).replaceAll("\\", "/"));
        void at;
      }
    }
  };
  for (const f of folders) walk(join(VANILLA, f));
  return out.sort();
}

const main = () => {
  const wanted = process.argv.slice(2);
  if (wanted.length) {
    for (const s of wanted) {
      const at = size(join(VANILLA, `${s}.png`));
      console.log(`${s}\t${at ? `${at.w}x${at.h}` : "MISSING"}`);
    }
    return;
  }
  const all = vanillaSprites();
  console.log(`${all.length} vanilla GUI/misc sprites`);
  for (const s of all) {
    const at = size(join(VANILLA, `${s}.png`));
    console.log(`${s}\t${at.w}x${at.h}`);
  }
};
if ((process.argv[1] ?? "").replaceAll("\\", "/").endsWith("tools/sizes.mjs")) main();
