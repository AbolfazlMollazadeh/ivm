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
* **Density:** one list or one chart per card, problems first, no number twice
  on a page. Details open on request.
* **Words:** written for operators who do not know networks. A problem answers
  what happened, why it matters, the most likely cause, how sure IVM is and
  what to do. An unproven cause is called probable or possible. Technical
  words stand only next to a "?" that explains them (`WORDS` in `ui.js`) or
  behind "Evidence and technical details"; `tests/preview/test.mjs` checks it.
* **States of a monitor:** healthy, degraded, failing, partly failing, stale,
  waiting, not supported, paused, maintenance; a server is online or offline.
* **Asking first:** whatever deletes, disconnects or resets names its
  consequence and needs a second click.
* **Type:** the fonts of the system, tabular numerals for measurements.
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
uses every page of it and `tests/browser/readme-shots.mjs` photographs it.
