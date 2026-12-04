# Brand images shown in the app (Settings -> About)

- `ferris.png`: Ferris the Rust crab, "rustacean-flat-happy" from https://rustacean.net,
  by Karen Rustad Tölva, dedicated to the public domain (CC0).
- `github_mark.png`: the GitHub mark (https://github.com/logos), turned into an alpha mask
  so the app can draw it in the theme's colour; used only to link to the project's GitHub
  page, as GitHub's logo guidelines allow.

Packed as class-path resources on the PC (desktop/build.gradle.kts) and as assets in the APK
(app/build.gradle.kts); read through UiHooks.asset.
