// Checks every internal link of the built site (dist/): each href, src and srcset under the /castrel/ prefix must
// name a file that exists, and each #fragment an id on the target page. External links are listed, not fetched.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const DIST = new URL("./dist/", import.meta.url).pathname;
const PREFIX = "/castrel/";

function pages(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return pages(path);
    return name.endsWith(".html") ? [path] : [];
  });
}

const ids = new Map();
function idsOf(file) {
  if (!ids.has(file)) {
    const html = readFileSync(file, "utf8");
    ids.set(file, new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])));
  }
  return ids.get(file);
}

function target(url, from) {
  const [path, fragment] = url.split("#");
  let file;
  if (path === "") file = from;
  else if (path.startsWith(PREFIX)) {
    file = join(DIST, path.slice(PREFIX.length).split("?")[0]);
    if (path.endsWith("/")) file = join(file, "index.html");
  } else return { error: "root-relative link without the site prefix" };
  if (!existsSync(file)) return { error: "missing file" };
  if (fragment && file.endsWith(".html") && !idsOf(file).has(fragment)) return { error: `no #${fragment}` };
  return {};
}

let broken = 0;
const external = new Set();
for (const page of pages(DIST)) {
  const html = readFileSync(page, "utf8");
  const urls = [
    ...[...html.matchAll(/\s(?:href|src)="([^"]+)"/g)].map((m) => m[1]),
    ...[...html.matchAll(/\ssrcset="([^"]+)"/g)].flatMap((m) => m[1].split(",").map((s) => s.trim().split(" ")[0])),
    ...[...html.matchAll(/url\('([^']+)'\)/g)].map((m) => m[1]),
  ];
  for (const url of urls) {
    if (/^(https?:|mailto:)/.test(url)) {
      external.add(url);
      continue;
    }
    const { error } = target(url, page);
    if (error) {
      broken += 1;
      console.log(`${page.slice(DIST.length)}: ${url}: ${error}`);
    }
  }
}
console.log(`${pages(DIST).length} pages, ${broken} broken internal links, ${external.size} external links:`);
for (const url of [...external].sort()) console.log(`  ${url}`);
process.exit(broken ? 1 : 0);
