# IVM design

* **Language:** the dashboard is English. Telegram messages, the terminal
  menu and the guides are available in English and Persian.
* **Palette:** near-black or near-white surfaces, one gold accent for the
  brand, primary buttons and the selected item. Status colours always come
  with text. No glows, halos or gradients behind content.
* **Focus:** keyboard focus is a neutral outline, never gold, and never
  removed (`tests/browser/focus-styles.mjs`).
* **Theme:** system, light or dark (`src/web/assets/shell.js`), shared by the
  sign-in page and the dashboard and applied before the first paint.
* **Type:** bundled fonts only, tabular numerals for measurements.
* **States:** loading, empty, waiting, stale, failed and unsupported are shown
  as what they are. Gaps stay gaps; nothing unmeasured is green.
* **Charts:** solid thin lines, faint horizontal grid, labelled axes. A line
  is never drawn across missing data, a lone reading is a point, and outages
  are bands. An entrance plays once, never on a refresh.
* **Motion:** 150–350 ms, transform and opacity, for page changes, dialogs,
  menus, theme and connection progress. It explains a change, stops in hidden
  tabs and is off with `prefers-reduced-motion`.
* **Layout:** 320 px and up without horizontal scrolling; dialogs become
  bottom sheets on phones and stay above the keyboard.

`tests/preview/build.py OUT.html` packs the production dashboard with
synthetic answers into one file that works offline; `tests/preview/test.mjs`
uses every page of it.

`tests/preview/site.py OUT-DIR` builds the same as a static website, the
[live demo](https://abolfazlmollazadeh.github.io/ivm/). It uses the unchanged
dashboard files, and its content policy blocks every network request.
`.github/workflows/pages.yml` deploys it when `main` changes.

Screenshots: `tests/browser/demo-data.py` fills a throwaway instance and
`tests/browser/readme-shots.mjs` photographs it. Motion previews:
`tests/browser/record.mjs`.
