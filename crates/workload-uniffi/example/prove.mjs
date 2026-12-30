import { execFile, execFileSync, spawn } from "node:child_process";
import { existsSync, openSync, readdirSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { homedir, tmpdir } from "node:os";
import { join, normalize } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";

const EXPO = "node_modules/.bin/expo";
const UNTIL_THE_RESULT_IS_DRAWN = 2_000;

const platforms = { android, ios, web };
const platform = process.argv[2];
if (!Object.hasOwn(platforms, platform)) {
  console.error("usage: node prove.mjs android|ios|web");
  process.exit(2);
}

process.chdir(import.meta.dirname);
const app = JSON.parse(await readFile("app.json", "utf8")).expo;
process.env.CI ??= "1";
process.env.EXPO_NO_TELEMETRY ??= "1";
await mkdir("proof", { recursive: true });
for (const extension of ["log", "png", "txt"]) {
  await rm(`proof/${platform}.${extension}`, { force: true });
}

await installPackage();
const expected = await resultInNode();
const printed = await platforms[platform]();
await writeFile(`proof/${platform}.txt`, `WORKLOAD_SPIKE ${printed}\n`);
console.log(`WORKLOAD_SPIKE ${printed}`);
if (printed !== expected) {
  throw new Error(`the app's result differs from the result in Node.js:\n${expected}`);
}
console.log(`The result on ${platform} is the same as in Node.js, byte for byte.`);

async function installPackage() {
  const lock = JSON.parse(await readFile("package-lock.json", "utf8"));
  if (lock.packages["node_modules/workload-uniffi"].integrity) {
    throw new Error(
      "delete the `integrity` of node_modules/workload-uniffi in package-lock.json: " +
        "with it, npm installs the build that it was made for from its cache, not the new one",
    );
  }
  const tarball = read("npm", ["pack", "--silent", "--pack-destination", "example"], { cwd: ".." });
  await rename(tarball, "workload-uniffi.tgz");
  run("npm", ["ci", "--ignore-scripts", "--no-audit", "--no-fund", "--prefer-offline"]);
}

async function resultInNode() {
  const { run } = await import("./spike.ts");
  const wasm = import.meta.resolve("workload-uniffi/workload_uniffi_bg.wasm");
  return JSON.stringify(await run(platform, await readFile(new URL(wasm))));
}

function printedIn(log) {
  const failure = log.match(/WORKLOAD_SPIKE_FAILED .*/);
  if (failure) {
    throw new Error(failure[0]);
  }
  const parts = [...log.matchAll(/WORKLOAD_SPIKE \d+\/(\d+) (.*)/g)];
  return parts.length > 0 && parts.length === Number(parts[0][1])
    ? parts.map(([, , part]) => part).join("")
    : undefined;
}

async function android() {
  const sdk = (process.env.ANDROID_HOME ??= join(homedir(), "Android/Sdk"));
  process.env.GRADLE_USER_HOME ??= join(import.meta.dirname, "../../../target/gradle");

  run(EXPO, ["prebuild", "--platform", "android", "--clean", "--no-install"]);
  const flags = [
    "--init-script=../build-tools.gradle",
    `-PreactNativeArchitectures=${readdirSync("node_modules/workload-uniffi/android/src/main/jniLibs").join()}`,
    "-Pandroid.builder.sdkDownload=false",
  ];
  process.env.JAVA_HOME ??= java17();
  run("./gradlew", ["--no-daemon", ":app:assembleRelease", ...flags], { cwd: "android" });

  const adb = join(sdk, "platform-tools/adb");
  const stopEmulator = process.env.ANDROID_SERIAL ? undefined : await startEmulator(sdk, adb);
  try {
    run(adb, ["install", "-r", "android/app/build/outputs/apk/release/app-release.apk"]);
    run(adb, ["shell", "am", "force-stop", app.android.package]);
    run(adb, ["logcat", "--clear"]);
    run(adb, ["shell", "am", "start", "-W", "-n", `${app.android.package}/.MainActivity`]);
    const log = () => read(adb, ["logcat", "-d", "-v", "raw", "-s", "ReactNativeJS"]);
    try {
      const result = await until("the app to print its result", 120, () => printedIn(log()));
      await sleep(UNTIL_THE_RESULT_IS_DRAWN);
      await writeFile("proof/android.png", execFileSync(adb, ["exec-out", "screencap", "-p"]));
      return result;
    } catch (error) {
      await writeFile("proof/android.log", execFileSync(adb, ["logcat", "-d"], { maxBuffer: 1e9 }));
      throw error;
    }
  } finally {
    await stopEmulator?.();
  }
}

/**
 * The Java 17 that Gradle downloads when it configures a React Native app. The Android Gradle Plugin of
 * React Native 0.86 fails on Java 24 and later, which Android Studio may include, so that one only
 * starts the download.
 */
function java17() {
  const jdks = join(process.env.GRADLE_USER_HOME, "jdks");
  const find = () => {
    const names = existsSync(jdks) ? readdirSync(jdks) : [];
    const name = names.find((name) => name.includes("-17-") && existsSync(join(jdks, name, "bin/java")));
    return name && join(jdks, name);
  };
  if (!find()) {
    const env = { ...process.env, JAVA_HOME: "/opt/android-studio/jbr" };
    run("./gradlew", ["--no-daemon", "help"], { cwd: "android", env });
  }
  const java = find();
  if (!java) {
    throw new Error(`Gradle put no Java 17 in ${jdks}; set JAVA_HOME to one`);
  }
  return java;
}

async function startEmulator(sdk, adb) {
  const port = "5580";
  const serial = (process.env.ANDROID_SERIAL = `emulator-${port}`);
  if (read(adb, ["devices"]).includes(serial)) {
    throw new Error(`${serial} is already running; stop it with \`adb -s ${serial} emu kill\``);
  }
  process.env.ANDROID_AVD_HOME ??= join(import.meta.dirname, "../../../target/avd");
  await mkdir(process.env.ANDROID_AVD_HOME, { recursive: true });
  const name = "workload-spike";
  const image = "system-images;android-36;google_apis_playstore;x86_64";
  const create = ["create", "avd", "--force", "--name", name, "--package", image];
  run(join(sdk, "cmdline-tools/latest/bin/avdmanager"), [...create, "--device", "pixel_6"]);

  const headless = ["-no-window", "-no-audio", "-no-boot-anim", "-gpu", "swiftshader_indirect"];
  const log = openSync("proof/emulator.log", "w");
  const emulator = spawn(
    join(sdk, "emulator/emulator"),
    ["-avd", name, "-port", port, "-no-snapshot", ...headless],
    { stdio: ["ignore", log, log] },
  );
  const exit = new Promise((resolve) => emulator.once("exit", resolve));
  const stop = async () => {
    emulator.kill();
    await exit;
  };
  try {
    await until("the emulator to start", 600, () => {
      if (emulator.exitCode !== null) {
        throw new Error("the emulator stopped; see proof/emulator.log");
      }
      return booted(adb);
    });
  } catch (error) {
    await stop();
    throw error;
  }
  return stop;
}

function booted(adb) {
  try {
    const stdio = ["ignore", "pipe", "ignore"];
    return read(adb, ["shell", "getprop", "sys.boot_completed"], { stdio }) === "1";
  } catch {
    return false;
  }
}

async function ios() {
  run(EXPO, ["prebuild", "--platform", "ios", "--clean", "--no-install"]);
  run("pod", ["install"], { cwd: "ios" });

  const { devices } = JSON.parse(read("xcrun", ["simctl", "list", "devices", "available", "--json"]));
  const iPhone = Object.values(devices)
    .flat()
    .find(({ name }) => name.startsWith("iPhone"));
  if (!iPhone) {
    throw new Error("Xcode has no iPhone simulator");
  }
  const { udid, state } = iPhone;

  const build = ["-configuration", "Release", "-derivedDataPath", "ios/build", "ONLY_ACTIVE_ARCH=YES"];
  const project = ["-workspace", "ios/WorkloadSpike.xcworkspace", "-scheme", "WorkloadSpike"];
  run("xcodebuild", ["-quiet", ...project, "-destination", `id=${udid}`, ...build, "build"]);

  run("xcrun", ["simctl", "bootstatus", udid, "-b"]);
  const only = 'subsystem == "com.facebook.react.log" AND category == "javascript"';
  const stream = ["log", "stream", "--level", "info", "--style", "ndjson", "--predicate", only];
  const log = spawn("xcrun", ["simctl", "spawn", udid, ...stream]);
  let events = "";
  log.stdout.setEncoding("utf8").on("data", (data) => (events += data));
  try {
    await sleep(5_000);
    run("xcrun", ["simctl", "install", udid, "ios/build/Build/Products/Release-iphonesimulator/WorkloadSpike.app"]);
    run("xcrun", ["simctl", "launch", "--terminate-running-process", udid, app.ios.bundleIdentifier]);
    const result = await until("the app to print its result", 120, () => printedIn(messages(events)));
    await sleep(UNTIL_THE_RESULT_IS_DRAWN);
    run("xcrun", ["simctl", "io", udid, "screenshot", "proof/ios.png"]);
    return result;
  } finally {
    log.kill();
    await writeFile("proof/ios.log", events);
    if (state === "Shutdown") {
      run("xcrun", ["simctl", "shutdown", udid]);
    }
  }
}

function messages(events) {
  const lines = events.split("\n").slice(0, -1);
  const json = lines.filter((line) => line.startsWith("{"));
  return json.map((line) => JSON.parse(line).eventMessage).join("\n");
}

async function web() {
  run(EXPO, ["export", "--platform", "web", "--output-dir", "dist"]);
  const server = createServer(serveExport).listen(0, "127.0.0.1");
  await new Promise((resolve) => server.once("listening", resolve));
  const profile = await mkdtemp(join(tmpdir(), "workload-spike-"));
  const flags = ["--headless", "--disable-gpu", `--user-data-dir=${profile}`, "--window-size=480,1200"];
  const url = `http://127.0.0.1:${server.address().port}/`;
  // Virtual time lets the page fetch the `.wasm` file and draw before Chromium saves the DOM.
  const save = ["--virtual-time-budget=10000", "--screenshot=proof/web.png", "--dump-dom", url];
  try {
    const chrome = promisify(execFile)(process.env.CHROME ?? "chromium", [...flags, ...save], {
      maxBuffer: 1e9,
      timeout: 120_000,
    });
    const { stdout: dom } = await chrome;
    const text = dom.match(/data-testid="spike"[^>]*>([^<]*)</)?.[1];
    if (!text) {
      throw new Error(`the page has no result:\n${dom}`);
    }
    const entities = { "&lt;": "<", "&gt;": ">", "&nbsp;": "\u00a0", "&amp;": "&" };
    return text.replace(/&(lt|gt|nbsp|amp);/g, (entity) => entities[entity]);
  } finally {
    server.close();
    await rm(profile, { recursive: true, force: true });
  }
}

async function serveExport({ url }, response) {
  const path = normalize(url === "/" ? "/index.html" : new URL(url, "http://localhost").pathname);
  const types = { html: "text/html", js: "text/javascript", wasm: "application/wasm" };
  try {
    const body = await readFile(join("dist", path));
    response.setHeader("Content-Type", types[path.split(".").pop()] ?? "application/octet-stream");
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
}

async function until(what, seconds, check) {
  const deadline = Date.now() + seconds * 1_000;
  for (;;) {
    const result = check();
    if (result) {
      return result;
    }
    if (Date.now() > deadline) {
      throw new Error(`waited ${seconds} seconds for ${what}`);
    }
    await sleep(1_000);
  }
}

function run(command, args, options) {
  console.log(`$ ${command} ${args.join(" ")}`);
  execFileSync(command, args, { stdio: ["ignore", "inherit", "inherit"], ...options });
}

function read(command, args, options) {
  const stdio = ["ignore", "pipe", "inherit"];
  return execFileSync(command, args, { encoding: "utf8", stdio, maxBuffer: 1e9, ...options }).trim();
}
