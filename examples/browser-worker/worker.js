// The dedicated worker that owns the dictionaries. Build the crate with wasm-bindgen --target web into ./pkg first.
import init, { Dictionaries } from "./pkg/browser_worker.js";

await init();
const dictionaries = await Dictionaries.open();

self.onmessage = async ({ data }) => {
    try {
        switch (data.type) {
            case "install": {
                const zip = new Uint8Array(await data.file.arrayBuffer());
                self.postMessage({ id: data.id, result: dictionaries.install(zip) });
                break;
            }
            case "list":
                self.postMessage({ id: data.id, result: dictionaries.list() });
                break;
            case "lookup":
                self.postMessage({ id: data.id, result: dictionaries.lookup(data.text, data.position) });
                break;
        }
    } catch (error) {
        self.postMessage({ id: data.id, error: String(error) });
    }
};
