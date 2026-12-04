// The dedicated worker that owns the dictionaries. Build the crate with wasm-bindgen --target web into ./pkg first.
import init, { Dictionaries } from "./pkg/browser_worker.js";

// The handler is set before the module loads, so no message is lost, and the chain handles messages one at a time: a
// lookup sent right after an install waits for the import to finish.
const ready = init().then(() => Dictionaries.open());
let queue = Promise.resolve();

self.onmessage = ({ data }) => {
    queue = queue
        .then(() => ready)
        .then((dictionaries) => handle(dictionaries, data))
        .catch((error) => self.postMessage({ id: data.id, error: String(error) }));
};

async function handle(dictionaries, data) {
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
}
