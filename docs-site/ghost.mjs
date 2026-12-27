// The ghost is a speech bubble with a wavy hem and a small tail. `belly` lengthens it to hold text.
const outline = belly => {
  const y = n => n + belly;
  return `M10 92C10 30 32 10 100 10C168 10 190 30 190 92V${y(148)}C190 ${y(168)} 197 ${y(182)} 213 ${y(189)}C197 ${y(198)} 178 ${y(196)} 164 ${y(184)}`
    + `C154 ${y(175)} 142 ${y(175)} 133 ${y(184)}C123 ${y(194)} 109 ${y(194)} 99 ${y(184)}C90 ${y(175)} 78 ${y(175)} 69 ${y(184)}C50 ${y(203)} 10 ${y(203)} 10 ${y(160)}Z`;
};

export const ghost = ({belly = 0, eyes = 82} = {}) =>
  `<svg class="ghost" viewBox="8 8 208 ${192 + belly}" aria-hidden="true" focusable="false"><path class="ghost-body" d="${outline(belly)}"/>`
  + `<g class="ghost-eyes"><ellipse cx="81" cy="${eyes}" rx="11" ry="17"/><ellipse cx="119" cy="${eyes}" rx="11" ry="17"/></g></svg>`;

// A wide ghost for longer texts: the page draws the body, these are its eyes and its hem.
export const ghostEyes = '<svg class="wide-eyes" viewBox="0 0 60 34" aria-hidden="true"><ellipse cx="11" cy="17" rx="11" ry="17"/><ellipse cx="49" cy="17" rx="11" ry="17"/></svg>';
export const ghostHem = '<svg class="wide-hem" viewBox="0 0 600 40" preserveAspectRatio="none" aria-hidden="true"><path d="M24 0C24 14 16 27 0 33C22 42 46 38 64 25C80 14 104 14 120 25C140 38 164 38 184 25C200 14 224 14 240 25C260 38 284 38 304 25C320 14 344 14 360 25C380 38 404 38 424 25C440 14 464 14 480 25C520 48 600 48 600 0Z"/></svg>';

// Larger eyes, so that they survive at 16 pixels.
export const mark = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="6 2 208 208"><path fill="#2F4BFF" d="${outline(0)}"/><g fill="#fff"><ellipse cx="72" cy="88" rx="17" ry="27"/><ellipse cx="128" cy="88" rx="17" ry="27"/></g></svg>\n`;
