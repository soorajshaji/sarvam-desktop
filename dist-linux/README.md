# dist-linux

Static Linux builds of Sarvam Studio's server, bundled into Desktop so Studio's **Export** can write
container images. `./scripts/fetch-studio.ps1` downloads them for the Studio version in `studio.version`.
They are not committed. Without them Desktop still builds; exports skip the images.
