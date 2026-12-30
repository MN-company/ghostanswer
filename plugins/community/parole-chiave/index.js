// Capitals and accents do not count: "Perché" is found by "perche".
const plain = text => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
// Whole words only: "casa" is not in "casale".
const has = (text, word) => ` ${plain(text).replace(/[^\p{L}\p{N}]+/gu, " ")} `.includes(` ${plain(word).replace(/[^\p{L}\p{N}]+/gu, " ").trim()} `);

/** @type {import("../../ghost").Plugin} */
export default {
  on: {
    async message({ chat, message }, ghost) {
      const { words, groups, pause } = ghost.settings;
      if (chat.group && !groups) return;
      const found = words.split(",").map(w => w.trim()).find(w => w && has(message.text, w));
      if (!found) return;
      const now = Date.parse(ghost.now), last = await ghost.store.get(chat.id);
      if (last && now - last < pause * 60000) return;
      await ghost.store.set(chat.id, now);
      const who = message.sender_name || chat.name || "qualcuno", where = chat.group ? ` in ${chat.name || "un gruppo"}` : "";
      await ghost.tell(`${who}${where} ha scritto «${found}»: ${message.text.slice(0, 300)}`);
    },
  },
};
