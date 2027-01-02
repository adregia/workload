# workload-uniffi example

A throwaway Expo app that proves `workload-uniffi` on each platform. It isn't a starting point for a real app. It calls
every function of the package with the same code on every platform, then shows and prints what they return.

`prove.mjs` installs the package from the tarball that `npm pack` makes, builds the app, and runs it. It
fails unless the app prints exactly what the package returns in Node.js. Run it from the repository's root:

```sh
just uniffi-example android   # or ios, or web
```

The printed line and a screenshot are saved in `proof/`.

| Platform  | Needs                                                                                    |
| --------- | ---------------------------------------------------------------------------------------- |
| `android` | The Android SDK in `ANDROID_HOME`, or in `~/Android/Sdk`, with the packages listed below |
| `ios`     | A Mac with Apple silicon, Xcode, and CocoaPods                                           |
| `web`     | Chromium as `chromium`, or another Chromium-based browser in `CHROME`                    |

For Android, the script starts its own emulator and stops it afterward. To use a device that's already
running, set `ANDROID_SERIAL`. The SDK packages are:

- `platform-tools`
- `platforms;android-36`
- `build-tools;36.0.0`
- `ndk;27.1.12297006`
- `cmake;3.22.1`
- `emulator` and `system-images;android-36;google_apis_playstore;x86_64`, for the script's own emulator

Gradle needs Java 17. If `JAVA_HOME` isn't set, the script uses the Java 17 that Gradle downloads into
`target/gradle`, and starts that download with the Java in Android Studio, which it expects in
`/opt/android-studio/jbr`.

The app is on Expo SDK 57 because the libraries in SDK 58 need `platforms;android-37.0`.

`package-lock.json` has no `integrity` for `workload-uniffi`. With one, npm would install the build that
it belongs to from its cache instead of the new build. `npm install` adds it back, so delete it again.
