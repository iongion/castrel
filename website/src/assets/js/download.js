// The home page's download cards: raise the visitor's own package and tag it, and point the hero's Download button at
// it. Linux browsers name the distribution in the user agent only sometimes (Firefox on Ubuntu and Fedora does); any
// other Linux, or no match, keeps the Flatpak, which runs everywhere. Without this script the Flatpak card is raised.
(() => {
  const cards = [...document.querySelectorAll(".download-card")];
  if (cards.length === 0) return;
  const agent = `${navigator.userAgent} ${navigator.platform || ""}`;
  const linux = /Linux|X11/i.test(agent) && !/Android/i.test(agent);
  const known = [
    [/Ubuntu|Debian|Mint|Pop!_OS|elementary/i, "deb"],
    [/Fedora|Red Hat/i, "rpm"],
    [/Arch|Manjaro|EndeavourOS/i, "arch"],
  ];
  const found = linux ? known.find(([pattern]) => pattern.test(agent)) : undefined;
  const chosen = found ? found[1] : "flatpak";
  const tag = !linux ? "Recommended" : found ? "Your system" : "Any Linux";

  for (const card of cards) {
    const current = card.dataset.package === chosen;
    card.classList.toggle("current", current);
    card.querySelector(".download-tag")?.remove();
    if (current) {
      const label = document.createElement("div");
      label.className = "download-tag";
      label.textContent = tag;
      card.prepend(label);
    }
  }

  const hero = document.getElementById("hero-download");
  const get = cards.find((card) => card.dataset.package === chosen)?.querySelector(".download-get");
  if (hero && get && linux) {
    hero.textContent = `Download ${get.dataset.format}`;
    hero.href = get.href;
  }
})();
