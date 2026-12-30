/** @type {import("../ghost").Plugin} */
export default {
  actions: {
    // Ghost runs this when you ask for it in your own chat, and puts the result into words.
    async latest_release(input, ghost) {
      const repository = input.repository || ghost.settings.repository;
      const r = await ghost.fetch(`https://api.github.com/repos/${repository}/releases/latest`);
      if (!r.ok) throw new Error(`GitHub answered ${r.status} for ${repository}`);
      const release = await r.json();
      return { repository, version: release.tag_name, published: release.published_at, page: release.html_url };
    },
  },
};
