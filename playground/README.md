# Tachibana Playground

Try Japanese word lookup with the [published browser package](../packages/tachibana/README.md).
The playground runs the engine in a worker. It keeps one dictionary in memory until you
replace it or reload the page. The sample entries come from [terms.tsv](terms.tsv).

## Run locally

From the repository root, use Node.js 24, npm and Python 3. Check them with
`node --version`, `npm --version` and `python3 --version`.

1. Install the pinned dependencies and build the static site.

   ```sh
   cd playground
   npm ci --ignore-scripts
   npm run build
   ```

   The build copies the browser package and its licenses to `dist/engine/` and creates `dist/sample.zip`.
   Rebuild after editing the site or the dictionary.

2. Run `npm start` and open [the playground](http://127.0.0.1:4174/).
   The first example highlights 食べました and shows 食べる. Tap 友 to see 友達.
   Use **Edit text** to try your own sentence and **Import ZIP** to replace the sample
   with a Yomitan v3 term dictionary. Reload to restore the sample.

3. Stop the server with Ctrl+C. In the same directory, run the browser tests.

   ```sh
   npx playwright install chromium
   npm test
   ```

   The suite checks selection, offsets, keyboard navigation, mobile layout and recovery
   after a broken ZIP. Set `JITENDEX_ZIP` to the absolute path of a Jitendex for Yomitan
   archive to include the full import test.

## GitHub Pages

The [deployment workflow](../.github/workflows/playground.yml) runs manually on `main`.
With GitHub Actions selected as the Pages source, **Deploy playground** tests the build
and publishes only `playground/dist/` at the project's Pages root. This replaces any site
already served there. To restore a previous build, revert the site changes on `main`
and run the workflow again.

## Troubleshooting

If the page stalls while loading, check that you opened the HTTP address above.
Opening the HTML file directly can block the worker and WebAssembly requests.
If an import fails, the current dictionary stays available. Choose a term dictionary
with definitions. A frequency list alone has no words to display.
