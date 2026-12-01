// Eleventy config for Castrel's website (https://iongion.github.io/castrel/). Sources in src/, output in dist/
// (git-ignored; pages.yml builds and publishes it). Markdown pages with Nunjucks layouts, no client JS: light and dark
// follow prefers-color-scheme, screenshots swap with <picture>.
import { HtmlBasePlugin } from "@11ty/eleventy";

import site from "./src/_data/site.js";

export default function (eleventyConfig) {
  // Served under /castrel/ on GitHub Pages: prefixes every root-relative href/src/srcset in the output.
  eleventyConfig.addPlugin(HtmlBasePlugin);

  eleventyConfig.addPassthroughCopy({ "src/static": "." });
  eleventyConfig.addPassthroughCopy({ "src/assets": "assets" });

  // The user guide's pages, ordered by their `order` front matter (the app's sidebar order).
  eleventyConfig.addCollection("help", (api) =>
    api.getFilteredByGlob("src/help/*.md").sort((a, b) => (a.data.order || 0) - (b.data.order || 0)),
  );

  // A screenshot in light and dark: {% shot "screencast", "What it shows" %} uses img/screencast-{light,dark}.png.
  eleventyConfig.addShortcode(
    "shot",
    (name, alt, width = 1200, height = 720) =>
      `<figure class="shot"><picture><source srcset="/img/${name}-dark.png" media="(prefers-color-scheme: dark)">` +
      `<img src="/img/${name}-light.png" alt="${alt}" width="${width}" height="${height}" loading="lazy"></picture>` +
      `<figcaption>${alt}</figcaption></figure>`,
  );

  // A libadwaita boxed list of rows: {% boxed %}{% row "Title", "What it does", "Default" %}…{% endboxed %}.
  eleventyConfig.addPairedShortcode("boxed", (content) => `<div class="boxed-list">${content.trim()}</div>`);
  eleventyConfig.addShortcode(
    "row",
    (title, subtitle = "", value = "", id = "") =>
      `<div class="row"${id ? ` id="${id}"` : ""}><div class="row-text"><span class="row-title">${title}</span>` +
      (subtitle ? `<span class="row-subtitle">${subtitle}</span>` : "") +
      `</div>${value ? `<span class="row-value">${value}</span>` : ""}</div>`,
  );

  // A symbolic icon from static/icons, drawn in the current colour.
  eleventyConfig.addShortcode(
    "icon",
    (name) => `<span class="icon" style="--icon:url('${site.pathPrefix}icons/${name}-symbolic.svg')" aria-hidden="true"></span>`,
  );

  return {
    dir: { input: "src", output: "dist", includes: "_includes", data: "_data" },
    pathPrefix: site.pathPrefix,
    markdownTemplateEngine: "njk",
    htmlTemplateEngine: "njk",
    templateFormats: ["njk", "md"],
  };
}
