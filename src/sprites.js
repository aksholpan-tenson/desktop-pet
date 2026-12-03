// Пиксельный котик — тот же, что на сайте-портфолио (DesktopPetScene.tsx).
// Каждая строка — ряд пикселей: "." прозрачный, остальные символы — цвета.

export const CAT_BODY = [
  "..........O...O.",
  ".........OPO.OPO",
  ".........OBBBBBO",
  "O........OBEBBEO",
  "OB.......OBBBBPO",
  ".OB......OBBBBBO",
  "..OBOOOOOOBBBBO.",
  "...OBBBBBBBBBBO.",
  "...OBBBBBBBBBO..",
  "...OSSSSSSSSSO..",
];
export const CAT_LEGS_A = ["..OBO.....OBO...", "..OO......OO...."];
export const CAT_LEGS_B = ["....OBO.OBO.....", "....OO..OO......"];

export const CAT_COLORS = {
  O: "#10213f",
  B: "#ffffff",
  S: "#c9d8ee",
  E: "#10213f",
  P: "#ff8fb8",
};
// Спящий котик: глаза закрыты (сливаются с мордочкой)
export const CAT_SLEEP_COLORS = { ...CAT_COLORS, E: "#8fa6c9" };

export const FILE = [
  "OOOOO...",
  "OWWWOO..",
  "OWWWOWO.",
  "OWWWOOOO",
  "OWWWWWWO",
  "OCCCCCWO",
  "OWWWWWWO",
  "OCCCCWWO",
  "OWWWWWWO",
  "OOOOOOOO",
];

// Цвет полосок на файле в лапах котика
export const CATEGORY_COLORS = {
  Documents: "#2f7de1",
  Images: "#22b35e",
  Archives: "#f08c1a",
  Installers: "#7a5cff",
  Video: "#e5484d",
  Music: "#e5489a",
  Code: "#14b8a6",
  Fonts: "#8b5a2b",
  Torrents: "#4f9a3a",
  Other: "#6b7a90",
  Empty: "#c9d8ee",
  "Empty folders": "#ffd76a",
  Duplicates: "#b05cff",
};

// Рисует спрайт как SVG-строку
export function sprite(rows, colors, className = "") {
  const w = rows[0].length;
  let rects = "";
  rows.forEach((row, y) => {
    [...row].forEach((c, x) => {
      if (c !== ".") rects += `<rect x="${x}" y="${y}" width="1" height="1" fill="${colors[c]}"/>`;
    });
  });
  return `<svg class="${className}" viewBox="0 0 ${w} ${rows.length}" shape-rendering="crispEdges" aria-hidden="true">${rects}</svg>`;
}

export const catFrames = (colors = CAT_COLORS) =>
  sprite([...CAT_BODY, ...CAT_LEGS_A], colors, "frame frame-a") +
  sprite([...CAT_BODY, ...CAT_LEGS_B], colors, "frame frame-b");

export const fileSprite = (category) =>
  sprite(FILE, { O: "#10213f", W: "#ffffff", C: CATEGORY_COLORS[category] ?? "#6b7a90" });
