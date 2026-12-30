// Metro serves this file as an asset, so the import is its URL. `init` can't find the file by itself,
// because Metro puts the code of the whole app in one script, which isn't next to it.
import url from "workload-uniffi/workload_uniffi_bg.wasm";

export default url;
